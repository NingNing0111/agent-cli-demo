use agent_cli::config::{AppConfig, Config, LLMProvider};
use agent_cli::skill::{SkillConfig, SkillDefine};
use agent_cli::terminal::{
    format_tool_result_content, draw_ui, CardType, ChatCard, TerminalGuard,
};
use agent_cli::tools;
use anyhow::Context;
use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use futures::StreamExt;
use rig::agent::MultiTurnStreamItem;
use rig::client::CompletionClient;
use rig::completion::Message;
use rig::streaming::{StreamedAssistantContent, StreamedUserContent, StreamingPrompt};
use std::collections::HashMap;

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
        "Agent CLI 已启动，按 Enter 发送，输入 /exit 退出。↑↓ 或 PgUp/PgDn 滚动会话区。",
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
                    KeyCode::Up => {
                        auto_follow = false;
                        scroll_offset = scroll_offset.saturating_sub(1);
                    }
                    KeyCode::Down => {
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
                                    thinking_idx = None;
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
                                    thinking_idx = None;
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
                                    let formatted_result =
                                        format_tool_result_content(&tool_result.content);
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
