use rig::completion::ToolDefinition;
use rig::tool::Tool;
use serde::Deserialize;
use serde_json::json;
use std::process::Command;

#[derive(Debug, thiserror::Error)]
pub enum CommandToolError {
    #[error("command execution failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid arguments: {0}")]
    InvalidArgs(String),
}

#[derive(Debug, Deserialize)]
pub struct RunCommandArgs {
    command: String,
    #[serde(default)]
    working_directory: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct RunCommandTool;

impl Tool for RunCommandTool {
    const NAME: &'static str = "run_command";
    type Error = CommandToolError;
    type Args = RunCommandArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Run a shell command and return stdout/stderr/exit_code".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": {
                        "type": "string",
                        "description": "Shell command to execute, e.g. ls -la"
                    },
                    "working_directory": {
                        "type": "string",
                        "description": "Optional working directory for this command"
                    }
                },
                "required": ["command"]
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        if args.command.trim().is_empty() {
            return Err(CommandToolError::InvalidArgs(
                "command cannot be empty".to_string(),
            ));
        }

        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(&args.command);
        if let Some(cwd) = args.working_directory.as_deref() {
            cmd.current_dir(cwd);
        }

        let output = cmd.output()?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let exit_code = output.status.code().unwrap_or(-1);

        Ok(format!(
            "exit_code: {exit_code}\nstdout:\n{stdout}\nstderr:\n{stderr}"
        ))
    }
}
