use std::path::PathBuf;

use rig::completion::ToolDefinition;
use rig::tool::Tool;
use serde::Deserialize;
use serde_json::json;

use crate::config::AppConfig;
use crate::skill::{SkillConfig, SkillDefine, SkillDownloadHelper};

#[derive(Debug, thiserror::Error)]
pub enum SkillToolError {
    #[error("skill not found: {0}")]
    NotFound(String),
    #[error("invalid arguments: {0}")]
    InvalidArgs(String),
    #[error(transparent)]
    Anyhow(#[from] anyhow::Error),
}

#[derive(Debug, Deserialize)]
pub struct GetSkillArgs {
    name: String,
}

#[derive(Debug, Deserialize)]
pub struct DownloadSkillArgs {
    source: String,
}

#[derive(Debug, Deserialize)]
pub struct ListSkillConfigsArgs {}

#[derive(Debug, Clone)]
pub struct GetSkillTool {
    pub app_config: AppConfig,
}

impl Tool for GetSkillTool {
    const NAME: &'static str = "get_skill";
    type Error = SkillToolError;
    type Args = GetSkillArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Load one skill by name and return its markdown content".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "Skill name under configured skill directory"
                    }
                },
                "required": ["name"]
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let configs = SkillConfig::load_skill_configs(self.app_config.clone());
        let config = configs
            .into_iter()
            .find(|cfg| cfg.name == args.name)
            .ok_or_else(|| SkillToolError::NotFound(args.name.clone()))?;

        let define = SkillDefine::from_config(&self.app_config, &config)?;
        Ok(define.content)
    }
}

#[derive(Debug, Clone)]
pub struct DownloadSkillTool {
    pub target_root: PathBuf,
}

impl Tool for DownloadSkillTool {
    const NAME: &'static str = "download_skill";
    type Error = SkillToolError;
    type Args = DownloadSkillArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "Download one or more skills from local path or git source".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "source": {
                        "type": "string",
                        "description": "Local directory or git url that contains SKILL.md directories"
                    }
                },
                "required": ["source"]
            }),
        }
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        if args.source.trim().is_empty() {
            return Err(SkillToolError::InvalidArgs("source cannot be empty".to_string()));
        }

        let installed = SkillDownloadHelper::download_skills(&args.source, &self.target_root)?;
        let names: Vec<String> = installed.into_iter().map(|x| x.name).collect();
        Ok(format!("installed skills: {}", names.join(", ")))
    }
}

#[derive(Debug, Clone)]
pub struct ListSkillConfigsTool {
    pub app_config: AppConfig,
}

impl Tool for ListSkillConfigsTool {
    const NAME: &'static str = "list_skill_configs";
    type Error = SkillToolError;
    type Args = ListSkillConfigsArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.to_string(),
            description: "List all available skill configs under configured skill directory"
                .to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
                "required": []
            }),
        }
    }

    async fn call(&self, _args: Self::Args) -> Result<Self::Output, Self::Error> {
        let configs = SkillConfig::load_skill_configs(self.app_config.clone());
        let data: Result<Vec<serde_json::Value>, SkillToolError> = configs
            .into_iter()
            .map(|cfg| {
                let define =
                    SkillDefine::from_config(&self.app_config, &cfg).map_err(SkillToolError::Anyhow)?;
                Ok(json!({
                    "name": define.name,
                    "description": define.description
                }))
            })
            .collect();

        serde_json::to_string_pretty(&data?).map_err(|e| SkillToolError::Anyhow(e.into()))
    }
}

