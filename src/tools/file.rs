use rig::completion::ToolDefinition;
use rig::tool::Tool;
use serde::Deserialize;
use serde_json::json;
use std::io::Write;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum FileToolError {
    #[error("file operation failed: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Deserialize)]
pub struct ReadFileArgs {
    path: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateFileArgs {
    path: String,
    #[serde(default)]
    content: String,
}

#[derive(Debug, Deserialize)]
pub struct WriteFileArgs {
    path: String,
    content: String,
}

#[derive(Debug, Deserialize)]
pub struct AppendFileArgs {
    path: String,
    content: String,
}

/// 一个最小可用的文件读取 Tool，实现 Rig 需要的 definition/call。
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct ReadFileTool;

impl Tool for ReadFileTool {
    const NAME: &'static str = "read_file";
    type Error = FileToolError;
    type Args = ReadFileArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Read UTF-8 text content from a local file path".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Absolute or relative file path to read"
                    }
                },
                "required": ["path"]
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let content = std::fs::read_to_string(args.path)?;
        Ok(content)
    }
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct CreateFileTool;

impl Tool for CreateFileTool {
    const NAME: &'static str = "create_file";
    type Error = FileToolError;
    type Args = CreateFileArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Create a new file and optionally write initial content".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Absolute or relative file path to create" },
                    "content": { "type": "string", "description": "Optional initial file content" }
                },
                "required": ["path"]
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        ensure_parent_dir(&args.path)?;
        std::fs::write(&args.path, args.content)?;
        Ok(format!("created file: {}", args.path))
    }
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct WriteFileTool;

impl Tool for WriteFileTool {
    const NAME: &'static str = "write_file";
    type Error = FileToolError;
    type Args = WriteFileArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Write content to a file (overwrite if exists)".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Absolute or relative file path to write" },
                    "content": { "type": "string", "description": "Content to write to the target file" }
                },
                "required": ["path", "content"]
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        ensure_parent_dir(&args.path)?;
        std::fs::write(&args.path, args.content)?;
        Ok(format!("wrote file: {}", args.path))
    }
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct AppendFileTool;

impl Tool for AppendFileTool {
    const NAME: &'static str = "append_file";
    type Error = FileToolError;
    type Args = AppendFileArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Append content to the end of a file".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Absolute or relative file path to append" },
                    "content": { "type": "string", "description": "Content to append to the target file" }
                },
                "required": ["path", "content"]
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        ensure_parent_dir(&args.path)?;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&args.path)?;
        file.write_all(args.content.as_bytes())?;
        Ok(format!("appended file: {}", args.path))
    }
}

fn ensure_parent_dir(path: &str) -> std::io::Result<()> {
    if let Some(parent) = Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    Ok(())
}