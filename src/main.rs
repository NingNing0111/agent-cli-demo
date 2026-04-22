use agent_cli::config::{AppConfig, Config, LLMProvider};
use agent_cli::skill::{SkillConfig, SkillDefine};
use agent_cli::tools;
use anyhow::Context;
use futures::StreamExt;
use rig::agent::MultiTurnStreamItem;
use rig::client::CompletionClient;
use rig::completion::Message;
use rig::message::ToolResultContent;
use rig::streaming::{StreamedAssistantContent, StreamedUserContent, StreamingPrompt};
use std::io::{self, Write};
use tokio::time::{Duration, sleep};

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
                .context("missing Anthropic api key: set llm_config.api_key or ANTHROPIC_API_KEY")?;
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
        .replace("{memoryDir}", &runtime_config.memory_dir.display().to_string())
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

    loop {
        print!("\nYou> ");
        io::stdout().flush().context("failed to flush stdout")?;

        let mut input = String::new();
        let read = io::stdin()
            .read_line(&mut input)
            .context("failed to read stdin")?;
        if read == 0 {
            println!("\n检测到 EOF，退出。");
            break;
        }

        let prompt = input.trim();
        if prompt.is_empty() {
            continue;
        }
        if matches!(prompt, "/exit" | "/quit") {
            println!("已退出。");
            break;
        }

        print!("Assistant> ");
        io::stdout().flush().ok();

        let mut stream = agent
            .stream_prompt(prompt)
            .with_history(history.clone())
            .multi_turn(16)
            .await;

        let mut tool_call_happened = false;
        let mut line_has_content = false;
        let mut in_thinking_line = false;
        let mut saw_stream_text = false;
        while let Some(item) = stream.next().await {
            match item {
                Ok(MultiTurnStreamItem::StreamAssistantItem(StreamedAssistantContent::Text(
                    text,
                ))) => {
                    if in_thinking_line {
                        println!();
                        in_thinking_line = false;
                    }
                    print!("{}", text.text);
                    io::stdout().flush().ok();
                    line_has_content = true;
                    saw_stream_text = true;
                }
                // Skip full reasoning blocks to avoid duplicated output with ReasoningDelta.
                Ok(MultiTurnStreamItem::StreamAssistantItem(StreamedAssistantContent::Reasoning(_))) => {}
                Ok(MultiTurnStreamItem::StreamAssistantItem(
                    StreamedAssistantContent::ReasoningDelta { reasoning, .. },
                )) => {
                    if !reasoning.is_empty() {
                        if !line_has_content {
                            println!();
                        }
                        if !in_thinking_line {
                            print!("[Thinking] ");
                            in_thinking_line = true;
                        }
                        print!("{reasoning}");
                        io::stdout().flush().ok();
                        line_has_content = true;
                    }
                }
                Ok(MultiTurnStreamItem::StreamAssistantItem(StreamedAssistantContent::ToolCall {
                    tool_call,
                    internal_call_id,
                })) => {
                    tool_call_happened = true;
                    let args = serde_json::to_string_pretty(&tool_call.function.arguments)
                        .unwrap_or_else(|_| tool_call.function.arguments.to_string());
                    println!(
                        "\n\n---- TOOL CALL ----\nname: {}\ncall_id: {:?}\ninternal_id: {}\nargs:\n{}\n-------------------",
                        tool_call.function.name, tool_call.call_id, internal_call_id, args
                    );
                    in_thinking_line = false;
                }
                Ok(MultiTurnStreamItem::StreamUserItem(StreamedUserContent::ToolResult {
                    tool_result,
                    internal_call_id,
                })) => {
                    let formatted_result = format_tool_result_content(&tool_result.content);
                    println!(
                        "---- TOOL RESULT ----\ntool_id: {}\ncall_id: {:?}\ninternal_id: {}\nresult:\n{}\n---------------------",
                        tool_result.id,
                        tool_result.call_id,
                        internal_call_id,
                        formatted_result
                    );
                    in_thinking_line = false;
                }
                Ok(MultiTurnStreamItem::FinalResponse(res)) => {
                    if !saw_stream_text && !res.response().is_empty() {
                        for ch in res.response().chars() {
                            print!("{ch}");
                            io::stdout().flush().ok();
                            sleep(Duration::from_millis(8)).await;
                        }
                    }

                    if let Some(next_history) = res.history() {
                        history = next_history.to_vec();
                    } else if !res.response().is_empty() {
                        history.push(Message::user(prompt));
                        history.push(Message::assistant(res.response()));
                    }
                    if tool_call_happened {
                        println!("\n[Done] token_usage={:?}", res.usage());
                    } else {
                        println!("\n");
                    }
                    break;
                }
                Ok(_) => {}
                Err(err) => {
                    eprintln!("\n[Stream Error] {err}");
                    break;
                }
            }
        }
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
        rendered.join("\n")
    }
}
