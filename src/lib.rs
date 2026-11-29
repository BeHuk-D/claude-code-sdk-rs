mod client;
mod error;
mod events;
mod query;

pub use client::{
    ClaudeCode, ClaudeProbe, Effort, MINIMUM_CLAUDE_CODE_VERSION, PermissionMode,
    PermissionPromptMcp,
};
pub use error::{Error, Result};
pub use events::{
    ApiRetryEvent, AssistantEvent, CompactBoundaryEvent, CompactMetadata, ContentBlock, Event,
    HookResponseEvent, InitEvent, Message, PermissionDeniedEvent, RateLimitEvent, RateLimitInfo,
    ResultMessage, StatusEvent, StreamEvent, SubagentRetry, SystemEvent, SystemPayload,
    ToolProgressEvent, UserEvent,
};
pub use query::{Query, Session, Turn};
