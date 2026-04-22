use rig::completion::ToolDefinition;
use rig::tool::Tool;
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;

use crate::memory::AgentMemory;

#[derive(Debug, thiserror::Error)]
pub enum MemoryToolError {
    #[error("invalid arguments: {0}")]
    InvalidArgs(String),
    #[error(transparent)]
    Anyhow(#[from] anyhow::Error),
}

#[derive(Debug, Deserialize)]
pub struct AddMemoryArgs {
    content: String,
}

#[derive(Debug, Deserialize)]
pub struct QueryMemoryArgs {
    query: String,
    #[serde(default = "default_query_limit")]
    limit: usize,
}

#[derive(Debug, Deserialize)]
pub struct ReadMemoryArgs {
    #[serde(default)]
    date: Option<String>,
}

fn default_query_limit() -> usize {
    20
}

#[derive(Debug, Clone)]
pub struct AddMemoryTool {
    pub memory_dir: PathBuf,
}

impl Tool for AddMemoryTool {
    const NAME: &'static str = "add_memory";
    type Error = MemoryToolError;
    type Args = AddMemoryArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Append a memory entry into today's memory markdown file".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "content": { "type": "string", "description": "Memory content to add" }
                },
                "required": ["content"]
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let memory = AgentMemory::new(self.memory_dir.clone());
        let path = memory.add_memory(&args.content)?;
        Ok(format!("memory saved: {}", path.display()))
    }
}

#[derive(Debug, Clone)]
pub struct QueryMemoryTool {
    pub memory_dir: PathBuf,
}

impl Tool for QueryMemoryTool {
    const NAME: &'static str = "query_memory";
    type Error = MemoryToolError;
    type Args = QueryMemoryArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Search memory markdown files by keyword and return matching lines"
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Keyword to search in memory" },
                    "limit": { "type": "integer", "description": "Maximum number of matches", "default": 20 }
                },
                "required": ["query"]
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        if args.limit == 0 {
            return Err(MemoryToolError::InvalidArgs(
                "limit must be greater than 0".to_string(),
            ));
        }

        let memory = AgentMemory::new(self.memory_dir.clone());
        let hits = memory.query_memory(&args.query, args.limit)?;
        let view: Vec<serde_json::Value> = hits
            .into_iter()
            .map(|h| {
                json!({
                    "file": h.file.display().to_string(),
                    "line": h.line,
                    "content": h.content
                })
            })
            .collect();
        serde_json::to_string_pretty(&view).map_err(|e| MemoryToolError::Anyhow(e.into()))
    }
}

#[derive(Debug, Clone)]
pub struct ReadMemoryTool {
    pub memory_dir: PathBuf,
}

impl Tool for ReadMemoryTool {
    const NAME: &'static str = "read_memory";
    type Error = MemoryToolError;
    type Args = ReadMemoryArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Read a memory markdown file by date (yyyy-MM-dd), default today"
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "date": { "type": "string", "description": "Date string in yyyy-MM-dd" }
                },
                "required": []
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let memory = AgentMemory::new(self.memory_dir.clone());
        let (date, content) = memory.read_memory_by_str_date(args.date.as_deref())?;
        Ok(format!("date: {date}\n{content}"))
    }
}
