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
    RateLimit(RateLimitEvent),
    ToolProgress(ToolProgressEvent),
    Unknown(Value),
}

impl Event {
    pub fn parse(line: &str) -> crate::Result<Self> {
        let value: Value =
            serde_json::from_str(line).map_err(|source| Error::json(line, source))?;
        Self::from_value(value).map_err(|source| Error::json(line, source))
    }

    pub fn parse_tolerant(line: &str) -> crate::Result<Self> {
        let value: Value =
            serde_json::from_str(line).map_err(|source| Error::json(line, source))?;
        Ok(Self::from_value_tolerant(value))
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
            "rate_limit_event" => Ok(Self::RateLimit(serde_json::from_value(value)?)),
            "tool_progress" => Ok(Self::ToolProgress(serde_json::from_value(value)?)),
            _ => Ok(Self::Unknown(value)),
        }
    }

    fn from_value_tolerant(value: Value) -> Self {
        match Self::from_value(value.clone()) {
            Ok(event) => event,
            Err(_) => Self::Unknown(value),
        }
    }

    pub fn session_id(&self) -> Option<&str> {
        match self {
            Self::System(event) => event.session_id.as_deref(),
            Self::Assistant(event) => Some(&event.session_id),
            Self::User(event) => Some(&event.session_id),
            Self::Stream(event) => Some(&event.session_id),
            Self::Result(event) => Some(&event.session_id),
            Self::RateLimit(event) => event.session_id.as_deref(),
            Self::ToolProgress(event) => Some(&event.session_id),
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

#[derive(Debug, Clone)]
pub enum SystemPayload {
    Init(InitEvent),
    CompactBoundary(CompactBoundaryEvent),
    Status(StatusEvent),
    ApiRetry(ApiRetryEvent),
    HookResponse(HookResponseEvent),
    PermissionDenied(PermissionDeniedEvent),
    Other {
        subtype: String,
        data: Map<String, Value>,
    },
}

impl SystemEvent {
    pub fn payload(&self) -> SystemPayload {
        let value = self.raw_value();
        let parsed = match self.subtype.as_str() {
            "init" => serde_json::from_value(value.clone())
                .ok()
                .map(SystemPayload::Init),
            "compact_boundary" => serde_json::from_value(value.clone())
                .ok()
                .map(SystemPayload::CompactBoundary),
            "status" => serde_json::from_value(value.clone())
                .ok()
                .map(SystemPayload::Status),
            "api_retry" => serde_json::from_value(value.clone())
                .ok()
                .map(SystemPayload::ApiRetry),
            "hook_response" => serde_json::from_value(value.clone())
                .ok()
                .map(SystemPayload::HookResponse),
            "permission_denied" => serde_json::from_value(value.clone())
                .ok()
                .map(SystemPayload::PermissionDenied),
            _ => None,
        };
        parsed.unwrap_or_else(|| SystemPayload::Other {
            subtype: self.subtype.clone(),
            data: match value {
                Value::Object(map) => map,
                _ => Map::new(),
            },
        })
    }

    fn raw_value(&self) -> Value {
        let mut map = self.extra.clone();
        map.insert("type".to_owned(), Value::String("system".to_owned()));
        map.insert("subtype".to_owned(), Value::String(self.subtype.clone()));
        if let Some(session_id) = &self.session_id {
            map.insert("session_id".to_owned(), Value::String(session_id.clone()));
        }
        Value::Object(map)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct InitEvent {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default)]
    pub claude_code_version: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default, rename = "permissionMode")]
    pub permission_mode: Option<String>,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CompactBoundaryEvent {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default)]
    pub compact_metadata: Option<CompactMetadata>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CompactMetadata {
    #[serde(default)]
    pub trigger: String,
    #[serde(default)]
    pub pre_tokens: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StatusEvent {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default, rename = "permissionMode")]
    pub permission_mode: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApiRetryEvent {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default)]
    pub attempt: Option<u32>,
    #[serde(default)]
    pub max_retries: Option<u32>,
    #[serde(default)]
    pub retry_delay_ms: Option<u64>,
    #[serde(default)]
    pub error_status: Option<u16>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub no_response: Option<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HookResponseEvent {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default)]
    pub hook_id: Option<String>,
    #[serde(default)]
    pub hook_name: Option<String>,
    #[serde(default)]
    pub hook_event: Option<String>,
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub stdout: Option<String>,
    #[serde(default)]
    pub stderr: Option<String>,
    #[serde(default)]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub outcome: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PermissionDeniedEvent {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default)]
    pub tool_name: Option<String>,
    #[serde(default)]
    pub tool_use_id: Option<String>,
    #[serde(default)]
    pub decision_reason_type: Option<String>,
    #[serde(default)]
    pub decision_reason: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RateLimitEvent {
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(default)]
    pub rate_limit_info: Option<RateLimitInfo>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RateLimitInfo {
    #[serde(default)]
    pub status: String,
    #[serde(default, rename = "resetsAt")]
    pub resets_at: Option<f64>,
    #[serde(default)]
    pub utilization: Option<f64>,
    #[serde(default, rename = "errorCode")]
    pub error_code: Option<String>,
    #[serde(default, rename = "canUserPurchaseCredits")]
    pub can_user_purchase_credits: Option<bool>,
    #[serde(default, rename = "hasChargeableSavedPaymentMethod")]
    pub has_chargeable_saved_payment_method: Option<bool>,
    #[serde(default, rename = "overageEnabled")]
    pub overage_enabled: Option<bool>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ToolProgressEvent {
    #[serde(default)]
    pub tool_use_id: String,
    #[serde(default)]
    pub tool_name: String,
    #[serde(default)]
    pub parent_tool_use_id: Option<String>,
    #[serde(default)]
    pub elapsed_time_seconds: Option<f64>,
    #[serde(default)]
    pub task_id: Option<String>,
    #[serde(default)]
    pub heartbeat: bool,
    #[serde(default)]
    pub subagent_type: Option<String>,
    #[serde(default)]
    pub subagent_retry: Option<SubagentRetry>,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub uuid: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SubagentRetry {
    #[serde(default)]
    pub agent_id: String,
    #[serde(default)]
    pub attempt: u32,
    #[serde(default)]
    pub max_retries: u32,
    #[serde(default)]
    pub retry_delay_ms: u64,
    #[serde(default)]
    pub error_status: Option<u16>,
    #[serde(default)]
    pub error_category: String,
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
        let event = parse(r#"{"type":"future_event","session_id":"abc","info":{}}"#);
        match event {
            Event::Unknown(value) => assert_eq!(
                value.get("type").and_then(Value::as_str),
                Some("future_event")
            ),
            _ => panic!("expected unknown event"),
        }
    }

    #[test]
    fn parses_event_lines() {
        let event = Event::parse(r#"{"type":"future_event","session_id":"abc"}"#).unwrap();
        assert_eq!(event.session_id(), Some("abc"));
    }

    #[test]
    fn parses_rate_limit_event() {
        let event = parse(
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":1798761600000,"utilization":0.82,"overageEnabled":true},"uuid":"u1","session_id":"abc"}"#,
        );
        match event {
            Event::RateLimit(rate_limit) => {
                assert_eq!(rate_limit.session_id.as_deref(), Some("abc"));
                assert_eq!(rate_limit.uuid.as_deref(), Some("u1"));
                let info = rate_limit.rate_limit_info.unwrap();
                assert_eq!(info.status, "allowed_warning");
                assert_eq!(info.resets_at, Some(1_798_761_600_000.0));
                assert_eq!(info.utilization, Some(0.82));
                assert_eq!(info.overage_enabled, Some(true));
            }
            _ => panic!("expected rate limit event"),
        }
    }

    #[test]
    fn parses_tool_progress_event() {
        let event = parse(
            r#"{"type":"tool_progress","tool_use_id":"toolu_01","tool_name":"Bash","parent_tool_use_id":null,"elapsed_time_seconds":30.5,"heartbeat":true,"uuid":"u1","session_id":"abc"}"#,
        );
        match event {
            Event::ToolProgress(progress) => {
                assert_eq!(progress.tool_use_id, "toolu_01");
                assert_eq!(progress.tool_name, "Bash");
                assert_eq!(progress.elapsed_time_seconds, Some(30.5));
                assert!(progress.heartbeat);
                assert_eq!(progress.session_id, "abc");
            }
            _ => panic!("expected tool progress event"),
        }
    }

    #[test]
    fn parses_tool_progress_subagent_retry() {
        let event = parse(
            r#"{"type":"tool_progress","tool_use_id":"toolu_01","tool_name":"Agent","parent_tool_use_id":null,"elapsed_time_seconds":5,"subagent_retry":{"agent_id":"a1","attempt":2,"max_retries":10,"retry_delay_ms":1500,"error_status":529,"error_category":"overloaded"},"uuid":"u1","session_id":"abc"}"#,
        );
        match event {
            Event::ToolProgress(progress) => {
                let retry = progress.subagent_retry.unwrap();
                assert_eq!(retry.agent_id, "a1");
                assert_eq!(retry.attempt, 2);
                assert_eq!(retry.error_status, Some(529));
                assert_eq!(retry.error_category, "overloaded");
            }
            _ => panic!("expected tool progress event"),
        }
    }

    #[test]
    fn parses_system_subtype_payloads() {
        let init = parse(
            r#"{"type":"system","subtype":"init","session_id":"abc","uuid":"u1","claude_code_version":"2.1.332","cwd":"/repo","model":"claude-sonnet-5-5","permissionMode":"dontAsk","tools":["Bash"],"skills":[],"capabilities":["interrupt_receipt_v1"]}"#,
        );
        match init {
            Event::System(system) => match system.payload() {
                SystemPayload::Init(event) => {
                    assert_eq!(event.claude_code_version.as_deref(), Some("2.1.332"));
                    assert_eq!(event.cwd.as_deref(), Some("/repo"));
                    assert_eq!(event.permission_mode.as_deref(), Some("dontAsk"));
                    assert_eq!(event.tools, vec!["Bash"]);
                    assert_eq!(event.capabilities, vec!["interrupt_receipt_v1"]);
                }
                other => panic!("expected init payload, got {other:?}"),
            },
            _ => panic!("expected system event"),
        }

        let compact = parse(
            r#"{"type":"system","subtype":"compact_boundary","session_id":"abc","uuid":"u2","compact_metadata":{"trigger":"auto","pre_tokens":123456}}"#,
        );
        match compact {
            Event::System(system) => match system.payload() {
                SystemPayload::CompactBoundary(event) => {
                    let metadata = event.compact_metadata.unwrap();
                    assert_eq!(metadata.trigger, "auto");
                    assert_eq!(metadata.pre_tokens, 123456);
                }
                other => panic!("expected compact payload, got {other:?}"),
            },
            _ => panic!("expected system event"),
        }

        let status = parse(
            r#"{"type":"system","subtype":"status","status":"compacting","session_id":"abc","uuid":"u3"}"#,
        );
        match status {
            Event::System(system) => match system.payload() {
                SystemPayload::Status(event) => {
                    assert_eq!(event.status.as_deref(), Some("compacting"));
                }
                other => panic!("expected status payload, got {other:?}"),
            },
            _ => panic!("expected system event"),
        }

        let retry = parse(
            r#"{"type":"system","subtype":"api_retry","attempt":2,"max_retries":10,"retry_delay_ms":1500,"error_status":529,"error":"overloaded","uuid":"u4","session_id":"abc"}"#,
        );
        match retry {
            Event::System(system) => match system.payload() {
                SystemPayload::ApiRetry(event) => {
                    assert_eq!(event.attempt, Some(2));
                    assert_eq!(event.max_retries, Some(10));
                    assert_eq!(event.error_status, Some(529));
                    assert_eq!(event.error.as_deref(), Some("overloaded"));
                }
                other => panic!("expected api retry payload, got {other:?}"),
            },
            _ => panic!("expected system event"),
        }

        let hook = parse(
            r#"{"type":"system","subtype":"hook_response","hook_id":"h1","hook_name":"PostToolUse:Bash","hook_event":"PostToolUse","output":"ok","stdout":"ok","stderr":"","exit_code":0,"outcome":"success","uuid":"u5","session_id":"abc"}"#,
        );
        match hook {
            Event::System(system) => match system.payload() {
                SystemPayload::HookResponse(event) => {
                    assert_eq!(event.hook_name.as_deref(), Some("PostToolUse:Bash"));
                    assert_eq!(event.exit_code, Some(0));
                    assert_eq!(event.outcome.as_deref(), Some("success"));
                }
                other => panic!("expected hook response payload, got {other:?}"),
            },
            _ => panic!("expected system event"),
        }
    }

    #[test]
    fn preserves_unknown_system_subtype_payload() {
        let event = parse(
            r#"{"type":"system","subtype":"future_status","session_id":"abc","detail":{"level":3}}"#,
        );
        match event {
            Event::System(system) => match system.payload() {
                SystemPayload::Other { subtype, data } => {
                    assert_eq!(subtype, "future_status");
                    assert_eq!(data.get("session_id").and_then(Value::as_str), Some("abc"));
                    assert_eq!(
                        data.get("detail")
                            .and_then(|detail| detail.get("level"))
                            .and_then(Value::as_u64),
                        Some(3)
                    );
                }
                other => panic!("expected other payload, got {other:?}"),
            },
            _ => panic!("expected system event"),
        }
    }

    #[test]
    fn tolerant_parsing_keeps_malformed_known_events() {
        let line = r#"{"type":"assistant","session_id":"abc"}"#;
        assert!(Event::parse(line).is_err());
        let event = Event::parse_tolerant(line).unwrap();
        match event {
            Event::Unknown(value) => {
                assert_eq!(value.get("type").and_then(Value::as_str), Some("assistant"))
            }
            other => panic!("expected unknown event, got {other:?}"),
        }
    }

    #[test]
    fn tolerant_parsing_still_rejects_invalid_json() {
        let error = Event::parse_tolerant("not json").unwrap_err();
        assert!(matches!(error, Error::Json { .. }), "error: {error:?}");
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
