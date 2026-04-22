pub mod file;
pub mod skill;
pub mod command;
pub mod memory;


use rig::tool::server::{ToolServer, ToolServerHandle};
use crate::config::AppConfig;
use self::command::RunCommandTool;
use self::file::{AppendFileTool, CreateFileTool, ReadFileTool, WriteFileTool};
use self::memory::{AddMemoryTool, QueryMemoryTool, ReadMemoryTool};
use self::skill::{DownloadSkillTool, GetSkillTool, ListSkillConfigsTool};

pub fn start_tool_server(app_config: AppConfig) -> ToolServerHandle {
    let skill_root = app_config.skill_dir.clone();
    ToolServer::new()
        .tool(ReadFileTool)
        .tool(CreateFileTool)
        .tool(WriteFileTool)
        .tool(AppendFileTool)
        .tool(RunCommandTool)
        .tool(AddMemoryTool {
            memory_dir: app_config.memory_dir.clone(),
        })
        .tool(QueryMemoryTool {
            memory_dir: app_config.memory_dir.clone(),
        })
        .tool(ReadMemoryTool {
            memory_dir: app_config.memory_dir.clone(),
        })
        .tool(GetSkillTool {
            app_config: app_config.clone(),
        })
        .tool(ListSkillConfigsTool {
            app_config: app_config.clone(),
        })
        .tool(DownloadSkillTool {
            target_root: skill_root,
        })
        .run()
}