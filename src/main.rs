use agent_cli::config::{AppConfig, Config, LLMProvider};
use agent_cli::skill::{SkillConfig, SkillDefine};
use agent_cli::tools;
use anyhow::Context;
use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use crossterm::execute;
use futures::StreamExt;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Text};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};
use rig::agent::MultiTurnStreamItem;
use rig::client::CompletionClient;
use rig::completion::Message;
use rig::message::ToolResultContent;
use rig::streaming::{StreamedAssistantContent, StreamedUserContent, StreamingPrompt};
use std::collections::HashMap;
use std::io;
use tui_markdown::from_str as markdown_to_text;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let app_config = AppConfig::from_yaml_file("config.yaml")?;
    let runtime_config = app_config.clone().to_runtime_config();
    let tool_server = tools::start_tool_server(app_config.clone());
    let preamble = build_preamble(&app_config, &runtime_config)?;

    println!("Agent CLI 已启动，输入 /exit 退出。");
    println!("当前模型: {}", app_config.llm_config.chat_model);

    match runtime_config.llm_provider {
        LLMProvider::OpenAI => {
            let api_key = runtime_config
                .llm_config
                .api_key
                .or_else(|| std::env::var("OPENAI_API_KEY").ok())
                .context("missing OpenAI api key: set llm_config.api_key or OPENAI_API_KEY")?;
            let client = rig::providers::openai::Client::builder()
                .api_key(&api_key)
                .base_url(runtime_config.llm_config.base_url)
                .build()?;
            let agent = client
                .agent(app_config.llm_config.chat_model)
                .max_tokens(2048)
                .preamble(&preamble)
                .tool_server_handle(tool_server)
                .build();
            run_repl(agent).await?;
        }
        LLMProvider::Anthropic => {
            let api_key = runtime_config
                .llm_config
                .api_key
                .or_else(|| std::env::var("ANTHROPIC_API_KEY").ok())
                .context(
                    "missing Anthropic api key: set llm_config.api_key or ANTHROPIC_API_KEY",
                )?;
            let client = rig::providers::anthropic::Client::builder()
                .api_key(&api_key)
                .base_url(runtime_config.llm_config.base_url)
                .build()?;
            let agent = client
                .agent(app_config.llm_config.chat_model)
                .max_tokens(2048)
                .preamble(&preamble)
                .tool_server_handle(tool_server)
                .build();
            run_repl(agent).await?;
        }
    }

    Ok(())
}

fn build_preamble(app_config: &AppConfig, runtime_config: &Config) -> anyhow::Result<String> {
    let template_path = resolve_prompt_template_path(runtime_config)?;
    let template = std::fs::read_to_string(&template_path).map_err(|e| {
        anyhow::anyhow!(
            "failed to read prompt template {}: {e}",
            template_path.display()
        )
    })?;

    let skills = build_skill_listing(app_config)?;
    let prompt = template
        .replace(
            "{memoryDir}",
            &runtime_config.memory_dir.display().to_string(),
        )
        .replace("{skills}", &skills);
    Ok(prompt)
}

fn build_skill_listing(app_config: &AppConfig) -> anyhow::Result<String> {
    let mut lines = Vec::new();
    for skill_config in SkillConfig::load_skill_configs(app_config.clone()) {
        let define = SkillDefine::from_config(app_config, &skill_config)?;
        lines.push(format!("{}：{}", define.name, define.description));
    }
    Ok(lines.join("\n"))
}

fn resolve_prompt_template_path(runtime_config: &Config) -> anyhow::Result<std::path::PathBuf> {
    if let Some(path) = &runtime_config.sys_prompt {
        return Ok(path.clone());
    }

    let candidate = std::path::PathBuf::from("AGENT_PROMPT.txt");
    if candidate.is_file() {
        return Ok(candidate);
    }

    anyhow::bail!("prompt template not found: AGENT_PROMPT.txt")
}

async fn run_repl<M, P>(agent: rig::agent::Agent<M, P>) -> anyhow::Result<()>
where
    M: rig::completion::CompletionModel + 'static,
    M::StreamingResponse: rig::wasm_compat::WasmCompatSend + rig::completion::GetTokenUsage,
    P: rig::agent::PromptHook<M> + 'static,
{
    let mut history: Vec<Message> = Vec::new();
    let mut cards = vec![ChatCard::new(
        CardType::Text,
        "System",
        "Agent CLI 已启动，按 Enter 发送，输入 /exit 退出。上下键或 j/k 可滚动会话区。",
    )];
    let mut input = String::new();
    let mut status = String::from("就绪");
    let mut scroll_offset: u16 = 0;
    let mut auto_follow = true;
    let mut active_tool_card_idx: Option<usize> = None;

    let mut terminal_guard = TerminalGuard::new()?;
    draw_ui(
        &mut terminal_guard.terminal,
        &cards,
        &input,
        &status,
        &mut scroll_offset,
        auto_follow,
    )?;

    loop {
        if event::poll(std::time::Duration::from_millis(120)).context("failed to poll event")? {
            if let Event::Key(key) = event::read().context("failed to read event")? {
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('e')
                {
                    if let Some(idx) = active_tool_card_idx {
                        if let Some(card) = cards.get_mut(idx) {
                            if matches!(card.card_type, CardType::Tool) {
                                card.expanded = !card.expanded;
                            }
                        }
                    }
                    draw_ui(
                        &mut terminal_guard.terminal,
                        &cards,
                        &input,
                        &status,
                        &mut scroll_offset,
                        auto_follow,
                    )?;
                    continue;
                }
                match key.code {
                    KeyCode::Backspace => {
                        input.pop();
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        auto_follow = false;
                        scroll_offset = scroll_offset.saturating_sub(1);
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        scroll_offset = scroll_offset.saturating_add(1);
                    }
                    KeyCode::PageUp => {
                        auto_follow = false;
                        scroll_offset = scroll_offset.saturating_sub(10);
                    }
                    KeyCode::PageDown => {
                        scroll_offset = scroll_offset.saturating_add(10);
                    }
                    KeyCode::Char(c) => {
                        input.push(c);
                    }
                    KeyCode::Enter => {
                        let prompt = input.trim().to_string();
                        if prompt.is_empty() {
                            continue;
                        }
                        if matches!(prompt.as_str(), "/exit" | "/quit") {
                            break;
                        }

                        cards.push(ChatCard::new(CardType::Text, "You", prompt.clone()));
                        let mut assistant_idx: Option<usize> = None;
                        let mut thinking_idx: Option<usize> = None;
                        let mut pending_tool_cards: HashMap<String, usize> = HashMap::new();
                        input.clear();
                        status = "Assistant 正在响应...".to_string();
                        auto_follow = true;
                        draw_ui(
                            &mut terminal_guard.terminal,
                            &cards,
                            &input,
                            &status,
                            &mut scroll_offset,
                            auto_follow,
                        )?;

                        let mut stream = agent
                            .stream_prompt(prompt.as_str())
                            .with_history(history.clone())
                            .multi_turn(16)
                            .await;

                        while let Some(item) = stream.next().await {
                            match item {
                                Ok(MultiTurnStreamItem::StreamAssistantItem(
                                    StreamedAssistantContent::Text(text),
                                )) => {
                                    let idx = match assistant_idx {
                                        Some(i) => i,
                                        None => {
                                            cards.push(ChatCard::new(CardType::Text, "Assistant", ""));
                                            let i = cards.len() - 1;
                                            assistant_idx = Some(i);
                                            i
                                        }
                                    };
                                    cards[idx].content.push_str(&text.text);
                                    auto_follow = true;
                                    draw_ui(
                                        &mut terminal_guard.terminal,
                                        &cards,
                                        &input,
                                        &status,
                                        &mut scroll_offset,
                                        auto_follow,
                                    )?;
                                }
                                Ok(MultiTurnStreamItem::StreamAssistantItem(
                                    StreamedAssistantContent::Reasoning(_),
                                )) => {}
                                Ok(MultiTurnStreamItem::StreamAssistantItem(
                                    StreamedAssistantContent::ReasoningDelta { reasoning, .. },
                                )) => {
                                    if !reasoning.is_empty() {
                                        let idx = match thinking_idx {
                                            Some(i) => i,
                                            None => {
                                                let i = if let Some(ai) = assistant_idx {
                                                    cards.insert(
                                                        ai,
                                                        ChatCard::new(CardType::Thinking, "Thinking", ""),
                                                    );
                                                    assistant_idx = Some(ai + 1);
                                                    ai
                                                } else {
                                                    cards.push(ChatCard::new(
                                                        CardType::Thinking,
                                                        "Thinking",
                                                        "",
                                                    ));
                                                    cards.len() - 1
                                                };
                                                thinking_idx = Some(i);
                                                i
                                            }
                                        };
                                        cards[idx].content.push_str(&reasoning);
                                        auto_follow = true;
                                        draw_ui(
                                            &mut terminal_guard.terminal,
                                            &cards,
                                            &input,
                                            &status,
                                            &mut scroll_offset,
                                            auto_follow,
                                        )?;
                                    }
                                }
                                Ok(MultiTurnStreamItem::StreamAssistantItem(
                                    StreamedAssistantContent::ToolCall {
                                        tool_call,
                                        internal_call_id,
                                    },
                                )) => {
                                    let args = serde_json::to_string_pretty(&tool_call.function.arguments)
                                        .unwrap_or_else(|_| tool_call.function.arguments.to_string());
                                    cards.push(ChatCard::new_tool(
                                        tool_call.function.name.clone(),
                                        tool_call.call_id.map(|id| id.to_string()),
                                        internal_call_id.clone(),
                                        args,
                                    ));
                                    let idx = cards.len() - 1;
                                    pending_tool_cards.insert(internal_call_id, idx);
                                    active_tool_card_idx = Some(idx);
                                    auto_follow = true;
                                    draw_ui(
                                        &mut terminal_guard.terminal,
                                        &cards,
                                        &input,
                                        &status,
                                        &mut scroll_offset,
                                        auto_follow,
                                    )?;
                                }
                                Ok(MultiTurnStreamItem::StreamUserItem(StreamedUserContent::ToolResult {
                                    tool_result,
                                    internal_call_id,
                                })) => {
                                    let formatted_result = format_tool_result_content(&tool_result.content);
                                    if let Some(idx) = pending_tool_cards.remove(&internal_call_id) {
                                        if let Some(card) = cards.get_mut(idx) {
                                            card.tool_response = Some(format!(
                                                "tool_id: {}\ncall_id: {:?}\ninternal_id: {}\nresult:\n{}",
                                                tool_result.id,
                                                tool_result.call_id,
                                                internal_call_id,
                                                formatted_result
                                            ));
                                        }
                                        active_tool_card_idx = Some(idx);
                                    } else {
                                        cards.push(ChatCard::new_tool(
                                            "unknown_tool".to_string(),
                                            tool_result.call_id.clone().map(|id| id.to_string()),
                                            internal_call_id.clone(),
                                            "(request unavailable)".to_string(),
                                        ));
                                        let idx = cards.len() - 1;
                                        if let Some(card) = cards.get_mut(idx) {
                                            card.tool_response = Some(format!(
                                                "tool_id: {}\ncall_id: {:?}\ninternal_id: {}\nresult:\n{}",
                                                tool_result.id,
                                                tool_result.call_id,
                                                internal_call_id,
                                                formatted_result
                                            ));
                                        }
                                        active_tool_card_idx = Some(idx);
                                    }
                                    auto_follow = true;
                                    draw_ui(
                                        &mut terminal_guard.terminal,
                                        &cards,
                                        &input,
                                        &status,
                                        &mut scroll_offset,
                                        auto_follow,
                                    )?;
                                }
                                Ok(MultiTurnStreamItem::FinalResponse(res)) => {
                                    if !res.response().is_empty() {
                                        let idx = match assistant_idx {
                                            Some(i) => i,
                                            None => {
                                                cards.push(ChatCard::new(CardType::Text, "Assistant", ""));
                                                cards.len() - 1
                                            }
                                        };
                                        if cards[idx].content.trim().is_empty() {
                                            cards[idx].content = res.response().to_string();
                                        }
                                    }

                                    if let Some(next_history) = res.history() {
                                        history = next_history.to_vec();
                                    } else if !res.response().is_empty() {
                                        history.push(Message::user(prompt.as_str()));
                                        history.push(Message::assistant(res.response()));
                                    }
                                    status = format!("完成，token_usage={:?}", res.usage());
                                    auto_follow = true;
                                    draw_ui(
                                        &mut terminal_guard.terminal,
                                        &cards,
                                        &input,
                                        &status,
                                        &mut scroll_offset,
                                        auto_follow,
                                    )?;
                                    break;
                                }
                                Ok(_) => {}
                                Err(err) => {
                                    cards.push(ChatCard::new(
                                        CardType::Tool,
                                        "Error",
                                        format!("[Stream Error] {err}"),
                                    ));
                                    status = "请求失败".to_string();
                                    auto_follow = true;
                                    draw_ui(
                                        &mut terminal_guard.terminal,
                                        &cards,
                                        &input,
                                        &status,
                                        &mut scroll_offset,
                                        auto_follow,
                                    )?;
                                    break;
                                }
                            }
                        }
                    }
                    KeyCode::Esc => break,
                    _ => {}
                }
            }
        }
        draw_ui(
            &mut terminal_guard.terminal,
            &cards,
            &input,
            &status,
            &mut scroll_offset,
            auto_follow,
        )?;
    }

    Ok(())
}

fn format_tool_result_content(content: &rig::OneOrMany<ToolResultContent>) -> String {
    let rendered: Vec<String> = content
        .iter()
        .map(|item| match item {
            ToolResultContent::Text(text) => text.text.clone(),
            ToolResultContent::Image(_) => "[image]".to_string(),
        })
        .collect();

    if rendered.is_empty() {
        "(empty)".to_string()
    } else {
        sanitize_for_tui(&rendered.join("\n"))
    }
}

fn draw_ui(
    terminal: &mut ratatui::Terminal<CrosstermBackend<io::Stdout>>,
    cards: &[ChatCard],
    input: &str,
    status: &str,
    scroll_offset: &mut u16,
    auto_follow: bool,
) -> anyhow::Result<()> {
    terminal
        .draw(|frame| {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .margin(1)
                .constraints([Constraint::Min(1), Constraint::Length(5), Constraint::Length(1)])
                .split(frame.area());

            let history_text = render_cards_text(cards);
            let max_scroll = compute_max_scroll(&history_text.to_string(), chunks[0].width, chunks[0].height);
            if auto_follow {
                *scroll_offset = max_scroll;
            } else {
                *scroll_offset = (*scroll_offset).min(max_scroll);
            }

            let history = Paragraph::new(history_text)
                .wrap(Wrap { trim: false })
                .scroll((*scroll_offset, 0))
                .block(
                    Block::default()
                        .title(format!("会话（滚动 {}/{}）", *scroll_offset, max_scroll))
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Cyan)),
                );
            frame.render_widget(history, chunks[0]);

            let input_box = Paragraph::new(Text::from(input))
                .wrap(Wrap { trim: false })
                .block(
                    Block::default()
                        .title("输入（Enter 发送，Esc 退出）")
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Green)),
                );
            frame.render_widget(input_box, chunks[1]);

            let status_bar = Paragraph::new(Text::from(status)).block(Block::default());
            frame.render_widget(status_bar, chunks[2]);
        })
        .context("failed to draw terminal ui")?;
    Ok(())
}

fn render_cards_text<'a>(cards: &'a [ChatCard]) -> Text<'a> {
    let mut lines: Vec<Line<'a>> = Vec::new();

    for (idx, card) in cards.iter().enumerate() {
        let label = match card.card_type {
            CardType::Thinking => "THINKING",
            CardType::Tool => "TOOL",
            CardType::Text => "TEXT",
        };
        lines.push(Line::raw(format!("╭─ {} · {}", label, card.title)));

        match card.card_type {
            CardType::Text => {
                let md = markdown_to_text(&card.content);
                if md.lines.is_empty() {
                    lines.push(Line::raw("│ "));
                } else {
                    for mut line in md.lines {
                        line.spans.insert(0, "│ ".into());
                        lines.push(line);
                    }
                }
            }
            CardType::Thinking => {
                if card.content.is_empty() {
                    lines.push(Line::raw("│ "));
                } else {
                    for line in card.content.lines() {
                        lines.push(Line::raw(format!("│ {}", line)));
                    }
                }
            }
            CardType::Tool => {
                lines.push(Line::raw(format!(
                    "│ tool: {}",
                    card.tool_name.as_deref().unwrap_or("unknown")
                )));
                lines.push(Line::raw(format!(
                    "│ 状态: {}",
                    if card.tool_response.is_some() {
                        "已完成"
                    } else {
                        "执行中"
                    }
                )));
                lines.push(Line::raw(format!(
                    "│ 详情: {} (按 Ctrl+E 展开/收起)",
                    if card.expanded { "已展开" } else { "已折叠" }
                )));

                if card.expanded {
                    lines.push(Line::raw("│ "));
                    lines.push(Line::raw("│ [request]"));
                    let request = sanitize_for_tui(&card.content);
                    for line in request.lines() {
                        lines.push(Line::raw(format!("│ {}", line)));
                    }
                    if let Some(response) = &card.tool_response {
                        lines.push(Line::raw("│ "));
                        lines.push(Line::raw("│ [response]"));
                        let response = sanitize_for_tui(response);
                        for line in response.lines() {
                            lines.push(Line::raw(format!("│ {}", line)));
                        }
                    }
                }
            }
        }

        lines.push(Line::raw("╰────────────────"));
        if idx + 1 < cards.len() {
            lines.push(Line::raw(""));
        }
    }

    Text::from(lines)
}

fn compute_max_scroll(history_text: &str, width: u16, height: u16) -> u16 {
    let inner_width = width.saturating_sub(2).max(1) as usize;
    let mut line_count: usize = 0;

    for raw_line in history_text.split('\n') {
        if raw_line.is_empty() {
            line_count += 1;
            continue;
        }
        let chars = raw_line.chars().count();
        let wrapped = chars.div_ceil(inner_width).max(1);
        line_count += wrapped;
    }

    let visible = height.saturating_sub(2) as usize;
    let overflow = line_count.saturating_sub(visible);
    overflow.min(u16::MAX as usize) as u16
}

fn sanitize_for_tui(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;

    while i < chars.len() {
        let c = chars[i];
        if c == '\u{1b}' {
            i += 1;
            if i < chars.len() && chars[i] == '[' {
                i += 1;
                while i < chars.len() {
                    let ch = chars[i];
                    if ('@'..='~').contains(&ch) {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
            continue;
        }

        match c {
            '\r' => out.push('\n'),
            '\n' | '\t' => out.push(c),
            ch if ch.is_control() => {}
            _ => out.push(c),
        }
        i += 1;
    }

    out
}

#[derive(Clone, Copy)]
enum CardType {
    Thinking,
    Tool,
    Text,
}

struct ChatCard {
    card_type: CardType,
    title: String,
    content: String,
    tool_name: Option<String>,
    tool_response: Option<String>,
    expanded: bool,
}

impl ChatCard {
    fn new(card_type: CardType, title: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            card_type,
            title: title.into(),
            content: content.into(),
            tool_name: None,
            tool_response: None,
            expanded: false,
        }
    }

    fn new_tool(
        tool_name: String,
        tool_call_id: Option<String>,
        tool_internal_id: String,
        request_args: String,
    ) -> Self {
        Self {
            card_type: CardType::Tool,
            title: "Tool".to_string(),
            content: format!(
                "name: {}\ncall_id: {:?}\ninternal_id: {}\nargs:\n{}",
                tool_name, tool_call_id, tool_internal_id, request_args
            ),
            tool_name: Some(tool_name),
            tool_response: None,
            expanded: false,
        }
    }
}

struct TerminalGuard {
    terminal: ratatui::Terminal<CrosstermBackend<io::Stdout>>,
}

impl TerminalGuard {
    fn new() -> anyhow::Result<Self> {
        enable_raw_mode().context("failed to enable raw mode")?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen).context("failed to enter alternate screen")?;
        let backend = CrosstermBackend::new(stdout);
        let terminal = ratatui::Terminal::new(backend).context("failed to init terminal ui")?;
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(self.terminal.backend_mut(), LeaveAlternateScreen);
        let _ = self.terminal.show_cursor();
    }
}
