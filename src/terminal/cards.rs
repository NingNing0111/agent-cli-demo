#[derive(Clone, Copy)]
pub enum CardType {
    Thinking,
    Tool,
    Text,
}

pub struct ChatCard {
    pub card_type: CardType,
    pub title: String,
    pub content: String,
    pub tool_name: Option<String>,
    pub tool_response: Option<String>,
    pub expanded: bool,
}

impl ChatCard {
    pub fn new(card_type: CardType, title: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            card_type,
            title: title.into(),
            content: content.into(),
            tool_name: None,
            tool_response: None,
            expanded: false,
        }
    }

    pub fn new_tool(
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
