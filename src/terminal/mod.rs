//! TUI：会话卡片、绘制与 raw 模式生命周期。

mod cards;
mod guard;
mod render;

pub use cards::{CardType, ChatCard};
pub use guard::TerminalGuard;
pub use render::{draw_ui, sanitize_for_tui};

use rig::message::ToolResultContent;
use rig::OneOrMany;

pub fn format_tool_result_content(content: &OneOrMany<ToolResultContent>) -> String {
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
