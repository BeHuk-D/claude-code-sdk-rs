use serde::Deserialize;
use serde_json::{Map, Value};

use crate::error::Error;

#[derive(Debug, Clone, Deserialize)]
pub struct Message {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub content: Vec<ContentBlock>,
    #[serde(default)]
    pub stop_reason: Option<String>,
    #[serde(default)]
    pub usage: Option<Value>,
}

impl Message {
    pub fn text(&self) -> String {
        self.content
            .iter()
            .filter_map(|block| match block {
                ContentBlock::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }
}

#[derive(Debug, Clone)]
pub enum ContentBlock {
    Text {
        text: String,
    },
    Thinking {
        thinking: String,
        signature: Option<String>,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        tool_use_id: String,
        content: Value,
        is_error: bool,
    },
    Other(Value),
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum KnownBlock {
    Text {
        #[serde(default)]
        text: String,
    },
    Thinking {
        #[serde(default)]
        thinking: String,
        #[serde(default)]
        signature: Option<String>,
    },
    ToolUse {
        #[serde(default)]
        id: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        input: Value,
    },
    ToolResult {
        #[serde(default)]
        tool_use_id: String,
        #[serde(default)]
        content: Value,
        #[serde(default)]
        is_error: bool,
    },
}

impl<'de> Deserialize<'de> for ContentBlock {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let block = serde_json::from_value::<KnownBlock>(value.clone()).ok();
        Ok(match block {
            Some(KnownBlock::Text { text }) => Self::Text { text },
            Some(KnownBlock::Thinking {
                thinking,
                signature,
            }) => Self::Thinking {
                thinking,
                signature,
            },
            Some(KnownBlock::ToolUse { id, name, input }) => Self::ToolUse { id, name, input },
            Some(KnownBlock::ToolResult {
                tool_use_id,
                content,
                is_error,
            }) => Self::ToolResult {
                tool_use_id,
                content,
                is_error,
            },
            None => Self::Other(value),
        })
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    System(SystemEvent),
    Assistant(AssistantEvent),
    User(UserEvent),
    Stream(StreamEvent),
    Result(Box<ResultMessage>),
    Unknown(Value),
}

impl Event {
    pub fn parse(line: &str) -> crate::Result<Self> {
        let value: Value =
            serde_json::from_str(line).map_err(|source| Error::json(line, source))?;
        Self::from_value(value).map_err(|source| Error::json(line, source))
    }

    pub(crate) fn from_value(value: Value) -> std::result::Result<Self, serde_json::Error> {
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        match kind.as_str() {
            "system" => Ok(Self::System(serde_json::from_value(value)?)),
            "assistant" => Ok(Self::Assistant(serde_json::from_value(value)?)),
            "user" => Ok(Self::User(serde_json::from_value(value)?)),
            "stream_event" => Ok(Self::Stream(serde_json::from_value(value)?)),
            "result" => Ok(Self::Result(Box::new(serde_json::from_value(value)?))),
            _ => Ok(Self::Unknown(value)),
        }
    }

    pub fn session_id(&self) -> Option<&str> {
        match self {
            Self::System(event) => event.session_id.as_deref(),
            Self::Assistant(event) => Some(&event.session_id),
            Self::User(event) => Some(&event.session_id),
            Self::Stream(event) => Some(&event.session_id),
            Self::Result(event) => Some(&event.session_id),
            Self::Unknown(value) => value.get("session_id").and_then(Value::as_str),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct SystemEvent {
    #[serde(default)]
    pub subtype: String,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssistantEvent {
    pub message: Message,
    #[serde(default)]
    pub parent_tool_use_id: Option<String>,
    pub session_id: String,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UserEvent {
    pub message: Message,
    #[serde(default)]
    pub parent_tool_use_id: Option<String>,
    pub session_id: String,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StreamEvent {
    pub event: Value,
    pub session_id: String,
    #[serde(default)]
    pub parent_tool_use_id: Option<String>,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default)]
    pub api_message_id: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl StreamEvent {
    pub fn text_delta(&self) -> Option<&str> {
        self.delta("text_delta")?.get("text")?.as_str()
    }

    pub fn thinking_delta(&self) -> Option<&str> {
        self.delta("thinking_delta")?.get("thinking")?.as_str()
    }

    pub fn partial_json(&self) -> Option<&str> {
        self.delta("input_json_delta")?
            .get("partial_json")?
            .as_str()
    }

    fn delta(&self, kind: &str) -> Option<&Value> {
        if self.event.get("type")?.as_str()? != "content_block_delta" {
            return None;
        }
        let delta = self.event.get("delta")?;
        if delta.get("type")?.as_str()? != kind {
            return None;
        }
        Some(delta)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ResultMessage {
    pub subtype: String,
    #[serde(default)]
    pub is_error: bool,
    #[serde(default)]
    pub result: Option<String>,
    pub session_id: String,
    #[serde(default)]
    pub total_cost_usd: Option<f64>,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    #[serde(default)]
    pub duration_api_ms: Option<u64>,
    #[serde(default)]
    pub num_turns: Option<u64>,
    #[serde(default)]
    pub stop_reason: Option<String>,
    #[serde(default)]
    pub usage: Option<Value>,
    #[serde(default)]
    pub permission_denials: Vec<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Event {
        let value: Value = serde_json::from_str(line).unwrap();
        Event::from_value(value).unwrap()
    }

    #[test]
    fn parses_init_event() {
        let event = parse(
            r#"{"type":"system","subtype":"init","session_id":"abc","tools":["Bash"],"model":"m"}"#,
        );
        match event {
            Event::System(system) => {
                assert_eq!(system.subtype, "init");
                assert_eq!(system.session_id.as_deref(), Some("abc"));
                assert_eq!(system.extra.get("model").and_then(Value::as_str), Some("m"));
            }
            _ => panic!("expected system event"),
        }
    }

    #[test]
    fn extracts_text_delta() {
        let event = parse(
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"pong"}},"session_id":"abc","parent_tool_use_id":null}"#,
        );
        match event {
            Event::Stream(stream) => {
                assert_eq!(stream.text_delta(), Some("pong"));
                assert_eq!(stream.thinking_delta(), None);
            }
            _ => panic!("expected stream event"),
        }
    }

    #[test]
    fn extracts_assistant_text() {
        let event = parse(
            r#"{"type":"assistant","message":{"id":"m1","role":"assistant","model":"x","content":[{"type":"text","text":"pong"}]},"session_id":"abc","parent_tool_use_id":null}"#,
        );
        match event {
            Event::Assistant(assistant) => assert_eq!(assistant.message.text(), "pong"),
            _ => panic!("expected assistant event"),
        }
    }

    #[test]
    fn keeps_unknown_content_block_payload() {
        let block: ContentBlock =
            serde_json::from_str(r#"{"type":"server_tool_use","id":"x"}"#).unwrap();
        match block {
            ContentBlock::Other(value) => {
                assert_eq!(value.get("id").and_then(Value::as_str), Some("x"));
            }
            other => panic!("expected other block, got {other:?}"),
        }
    }

    #[test]
    fn parses_result_event() {
        let event = parse(
            r#"{"type":"result","subtype":"success","is_error":false,"session_id":"abc","result":"pong","total_cost_usd":0.01,"permission_denials":[]}"#,
        );
        match event {
            Event::Result(result) => {
                assert_eq!(result.result.as_deref(), Some("pong"));
                assert!(!result.is_error);
                assert_eq!(result.session_id, "abc");
            }
            _ => panic!("expected result event"),
        }
    }

    #[test]
    fn keeps_unknown_events() {
        let event = parse(r#"{"type":"rate_limit_event","session_id":"abc","info":{}}"#);
        match event {
            Event::Unknown(value) => assert_eq!(
                value.get("type").and_then(Value::as_str),
                Some("rate_limit_event")
            ),
            _ => panic!("expected unknown event"),
        }
    }

    #[test]
    fn parses_event_lines() {
        let event = Event::parse(r#"{"type":"rate_limit_event","session_id":"abc"}"#).unwrap();
        assert_eq!(event.session_id(), Some("abc"));
    }

    #[test]
    fn json_errors_include_the_line() {
        let error = Event::parse("not json").unwrap_err();
        match error {
            Error::Json { line, .. } => assert_eq!(line, "not json"),
            other => panic!("unexpected error: {other:?}"),
        }
    }
}
