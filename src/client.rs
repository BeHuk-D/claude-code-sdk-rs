use std::collections::BTreeMap;
use std::fmt;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Map, Value};
use tokio::process::Command;

use crate::Error;
use crate::query::{Query, Session};

pub const MINIMUM_CLAUDE_CODE_VERSION: &str = "2.1.332";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeProbe {
    pub path: PathBuf,
    pub version: String,
    pub meets_minimum: bool,
}

#[derive(Clone)]
pub struct PermissionPromptMcp {
    server: String,
    tool: String,
    command: String,
    args: Vec<String>,
    env: BTreeMap<String, String>,
}

impl PermissionPromptMcp {
    pub fn new(command: impl Into<String>, tool: impl Into<String>) -> Self {
        Self {
            server: "permissions".to_owned(),
            tool: tool.into(),
            command: command.into(),
            args: Vec::new(),
            env: BTreeMap::new(),
        }
    }

    pub fn server(mut self, server: impl Into<String>) -> Self {
        self.server = server.into();
        self
    }

    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args = args.into_iter().map(Into::into).collect();
        self
    }

    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    pub fn tool_name(&self) -> String {
        if self.tool.starts_with("mcp__") {
            self.tool.clone()
        } else {
            format!("mcp__{}__{}", self.server, self.tool)
        }
    }

    pub fn config_json(&self) -> String {
        let mut server = Map::new();
        server.insert("command".to_owned(), Value::String(self.command.clone()));
        if !self.args.is_empty() {
            server.insert(
                "args".to_owned(),
                Value::Array(self.args.iter().cloned().map(Value::String).collect()),
            );
        }
        if !self.env.is_empty() {
            let env = self
                .env
                .iter()
                .map(|(key, value)| (key.clone(), Value::String(value.clone())))
                .collect();
            server.insert("env".to_owned(), Value::Object(env));
        }
        let mut servers = Map::new();
        servers.insert(self.server.clone(), Value::Object(server));
        let mut root = Map::new();
        root.insert("mcpServers".to_owned(), Value::Object(servers));
        Value::Object(root).to_string()
    }
}

impl fmt::Debug for PermissionPromptMcp {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PermissionPromptMcp")
            .field("server", &self.server)
            .field("tool", &self.tool_name())
            .field("command", &self.command)
            .field("args", &self.args)
            .field("env_keys", &self.env.keys().collect::<Vec<_>>())
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionMode {
    AcceptEdits,
    Auto,
    BypassPermissions,
    Manual,
    DontAsk,
    Plan,
}

impl PermissionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AcceptEdits => "acceptEdits",
            Self::Auto => "auto",
            Self::BypassPermissions => "bypassPermissions",
            Self::Manual => "manual",
            Self::DontAsk => "dontAsk",
            Self::Plan => "plan",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effort {
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

impl Effort {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClaudeCode {
    bin: PathBuf,
    model: Option<String>,
    fallback_model: Option<String>,
    effort: Option<Effort>,
    system_prompt: Option<String>,
    append_system_prompt: Option<String>,
    cwd: Option<PathBuf>,
    add_dirs: Vec<PathBuf>,
    allowed_tools: Vec<String>,
    disallowed_tools: Vec<String>,
    tools: Option<Vec<String>>,
    permission_mode: Option<PermissionMode>,
    permission_prompt_tool: Option<String>,
    permission_prompt_mcp: Option<PermissionPromptMcp>,
    mcp_configs: Vec<String>,
    strict_mcp_config: bool,
    settings: Option<String>,
    setting_sources: Option<String>,
    resume: Option<String>,
    session_id: Option<String>,
    fork_session: bool,
    include_partial_messages: bool,
    include_hook_events: bool,
    verbose: bool,
    no_session_persistence: bool,
    bare: bool,
    max_budget_usd: Option<f64>,
    json_schema: Option<String>,
    extra_args: Vec<String>,
    env: BTreeMap<String, String>,
    remove_env: Vec<String>,
    timeout: Option<Duration>,
}

impl Default for ClaudeCode {
    fn default() -> Self {
        let bin = std::env::var_os("CLAUDE_CODE_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("claude"));
        Self {
            bin,
            model: None,
            fallback_model: None,
            effort: None,
            system_prompt: None,
            append_system_prompt: None,
            cwd: None,
            add_dirs: Vec::new(),
            allowed_tools: Vec::new(),
            disallowed_tools: Vec::new(),
            tools: None,
            permission_mode: None,
            permission_prompt_tool: None,
            permission_prompt_mcp: None,
            mcp_configs: Vec::new(),
            strict_mcp_config: false,
            settings: None,
            setting_sources: None,
            resume: None,
            session_id: None,
            fork_session: false,
            include_partial_messages: false,
            include_hook_events: false,
            verbose: true,
            no_session_persistence: false,
            bare: false,
            max_budget_usd: None,
            json_schema: None,
            extra_args: Vec::new(),
            env: BTreeMap::new(),
            remove_env: Vec::new(),
            timeout: None,
        }
    }
}

impl ClaudeCode {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bin(mut self, path: impl Into<PathBuf>) -> Self {
        self.bin = path.into();
        self
    }

    pub fn model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    pub fn fallback_model(mut self, model: impl Into<String>) -> Self {
        self.fallback_model = Some(model.into());
        self
    }

    pub fn effort(mut self, effort: Effort) -> Self {
        self.effort = Some(effort);
        self
    }

    pub fn system_prompt(mut self, prompt: impl Into<String>) -> Self {
        self.system_prompt = Some(prompt.into());
        self
    }

    pub fn append_system_prompt(mut self, prompt: impl Into<String>) -> Self {
        self.append_system_prompt = Some(prompt.into());
        self
    }

    pub fn cwd(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cwd = Some(dir.into());
        self
    }

    pub fn add_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.add_dirs.push(dir.into());
        self
    }

    pub fn allowed_tools<I, S>(mut self, tools: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.allowed_tools = tools.into_iter().map(Into::into).collect();
        self
    }

    pub fn disallowed_tools<I, S>(mut self, tools: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.disallowed_tools = tools.into_iter().map(Into::into).collect();
        self
    }

    pub fn tools<I, S>(mut self, tools: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.tools = Some(tools.into_iter().map(Into::into).collect());
        self
    }

    pub fn permission_mode(mut self, mode: PermissionMode) -> Self {
        self.permission_mode = Some(mode);
        self
    }

    pub fn permission_prompt_tool(mut self, tool: impl Into<String>) -> Self {
        self.permission_prompt_tool = Some(tool.into());
        self
    }

    pub fn permission_prompt_mcp(mut self, prompt: PermissionPromptMcp) -> Self {
        self.permission_prompt_tool = Some(prompt.tool_name());
        self.permission_prompt_mcp = Some(prompt);
        self
    }

    pub fn timeout(mut self, limit: Duration) -> Self {
        self.timeout = Some(limit);
        self
    }

    pub fn mcp_config(mut self, config: impl Into<String>) -> Self {
        self.mcp_configs.push(config.into());
        self
    }

    pub fn strict_mcp_config(mut self, strict: bool) -> Self {
        self.strict_mcp_config = strict;
        self
    }

    pub fn settings(mut self, settings: impl Into<String>) -> Self {
        self.settings = Some(settings.into());
        self
    }

    pub fn setting_sources(mut self, sources: impl Into<String>) -> Self {
        self.setting_sources = Some(sources.into());
        self
    }

    pub fn resume(mut self, session_id: impl Into<String>) -> Self {
        self.resume = Some(session_id.into());
        self
    }

    pub fn session_id(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    pub fn fork_session(mut self, fork: bool) -> Self {
        self.fork_session = fork;
        self
    }

    pub fn include_partial_messages(mut self, include: bool) -> Self {
        self.include_partial_messages = include;
        self
    }

    pub fn include_hook_events(mut self, include: bool) -> Self {
        self.include_hook_events = include;
        self
    }

    pub fn verbose(mut self, verbose: bool) -> Self {
        self.verbose = verbose;
        self
    }

    pub fn no_session_persistence(mut self, disable: bool) -> Self {
        self.no_session_persistence = disable;
        self
    }

    pub fn bare(mut self, bare: bool) -> Self {
        self.bare = bare;
        self
    }

    pub fn max_budget_usd(mut self, budget: f64) -> Self {
        self.max_budget_usd = Some(budget);
        self
    }

    pub fn json_schema(mut self, schema: impl Into<String>) -> Self {
        self.json_schema = Some(schema.into());
        self
    }

    pub fn extra_arg(mut self, arg: impl Into<String>) -> Self {
        self.extra_args.push(arg.into());
        self
    }

    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    pub fn env_remove(mut self, key: impl Into<String>) -> Self {
        self.remove_env.push(key.into());
        self
    }

    pub fn session(&self, session_id: impl Into<String>) -> Session {
        Session::new(self.clone(), session_id.into())
    }

    pub async fn query(&self, prompt: impl Into<String>) -> crate::Result<Query> {
        self.spawn_query(prompt.into(), None).await
    }

    pub async fn probe(&self) -> crate::Result<ClaudeProbe> {
        let mut command = Command::new(&self.bin);
        command.arg("--version");
        self.configure_process(&mut command);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let output = command.output().await.map_err(|source| {
            if source.kind() == ErrorKind::NotFound {
                Error::CliNotFound {
                    path: self.bin.clone(),
                }
            } else {
                Error::Spawn(source)
            }
        })?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let text = if stdout.trim().is_empty() {
            stderr.trim()
        } else {
            stdout.trim()
        };
        let (version, meets_minimum) =
            parse_cli_version(text).ok_or_else(|| Error::VersionParse {
                output: text.to_owned(),
            })?;
        if !meets_minimum {
            return Err(Error::VersionTooOld {
                path: self.bin.clone(),
                found: version,
                minimum: MINIMUM_CLAUDE_CODE_VERSION.to_owned(),
            });
        }
        Ok(ClaudeProbe {
            path: self.bin.clone(),
            version,
            meets_minimum,
        })
    }

    fn configure_process(&self, command: &mut Command) {
        if let Some(dir) = &self.cwd {
            command.current_dir(dir);
        }
        for (key, value) in &self.env {
            command.env(key, value);
        }
        for key in &self.remove_env {
            command.env_remove(key);
        }
    }

    pub(crate) async fn spawn_query(
        &self,
        prompt: String,
        session_sink: Option<Arc<Mutex<String>>>,
    ) -> crate::Result<Query> {
        let mut command = Command::new(&self.bin);
        command.args(self.args());
        self.configure_process(&mut command);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let child = command.spawn().map_err(Error::Spawn)?;
        Ok(Query::new(child, prompt, self.timeout, session_sink))
    }

    pub fn args(&self) -> Vec<String> {
        let mut args = vec![
            "--print".to_string(),
            "--output-format".to_string(),
            "stream-json".to_string(),
        ];
        if let Some(tool) = &self.permission_prompt_tool {
            args.push("--permission-prompts".to_string());
            args.push("host".to_string());
            args.push("--permission-prompt-tool".to_string());
            args.push(tool.clone());
        } else {
            args.push("--permission-prompts".to_string());
            args.push("none".to_string());
        }

        if self.verbose {
            args.push("--verbose".to_string());
        }
        if self.include_partial_messages {
            args.push("--include-partial-messages".to_string());
        }
        if self.include_hook_events {
            args.push("--include-hook-events".to_string());
        }
        if self.no_session_persistence {
            args.push("--no-session-persistence".to_string());
        }
        if self.bare {
            args.push("--bare".to_string());
        }
        if let Some(model) = &self.model {
            args.push("--model".to_string());
            args.push(model.clone());
        }
        if let Some(model) = &self.fallback_model {
            args.push("--fallback-model".to_string());
            args.push(model.clone());
        }
        if let Some(effort) = self.effort {
            args.push("--effort".to_string());
            args.push(effort.as_str().to_string());
        }
        if let Some(prompt) = &self.system_prompt {
            args.push("--system-prompt".to_string());
            args.push(prompt.clone());
        }
        if let Some(prompt) = &self.append_system_prompt {
            args.push("--append-system-prompt".to_string());
            args.push(prompt.clone());
        }
        if let Some(mode) = self.permission_mode {
            args.push("--permission-mode".to_string());
            args.push(mode.as_str().to_string());
        }
        for dir in &self.add_dirs {
            args.push("--add-dir".to_string());
            args.push(dir.display().to_string());
        }
        if !self.allowed_tools.is_empty() {
            args.push("--allowedTools".to_string());
            args.push(self.allowed_tools.join(","));
        }
        if !self.disallowed_tools.is_empty() {
            args.push("--disallowedTools".to_string());
            args.push(self.disallowed_tools.join(","));
        }
        if let Some(tools) = &self.tools {
            args.push("--tools".to_string());
            args.push(tools.join(","));
        }
        for config in &self.mcp_configs {
            args.push("--mcp-config".to_string());
            args.push(config.clone());
        }
        if let Some(prompt) = &self.permission_prompt_mcp {
            args.push("--mcp-config".to_string());
            args.push(prompt.config_json());
        }
        if self.strict_mcp_config {
            args.push("--strict-mcp-config".to_string());
        }
        if let Some(settings) = &self.settings {
            args.push("--settings".to_string());
            args.push(settings.clone());
        }
        if let Some(sources) = &self.setting_sources {
            args.push("--setting-sources".to_string());
            args.push(sources.clone());
        }
        if let Some(session_id) = &self.resume {
            args.push("--resume".to_string());
            args.push(session_id.clone());
        }
        if let Some(session_id) = &self.session_id {
            args.push("--session-id".to_string());
            args.push(session_id.clone());
        }
        if self.fork_session {
            args.push("--fork-session".to_string());
        }
        if let Some(budget) = self.max_budget_usd {
            args.push("--max-budget-usd".to_string());
            args.push(budget.to_string());
        }
        if let Some(schema) = &self.json_schema {
            args.push("--json-schema".to_string());
            args.push(schema.clone());
        }
        for arg in &self.extra_args {
            args.push(arg.clone());
        }

        args
    }
}

fn parse_cli_version(output: &str) -> Option<(String, bool)> {
    output.split_whitespace().find_map(|token| {
        let token = token.trim_start_matches(['v', 'V']);
        let core = token
            .split(|character: char| !(character.is_ascii_digit() || character == '.'))
            .next()?;
        let (major, minor, patch) = version_parts(core)?;
        let version = format!("{major}.{minor}.{patch}");
        let minimum = version_parts(MINIMUM_CLAUDE_CODE_VERSION)?;
        Some((version, (major, minor, patch) >= minimum))
    })
}

fn version_parts(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has_pair(args: &[String], flag: &str, value: &str) -> bool {
        args.windows(2)
            .any(|pair| pair[0] == flag && pair[1] == value)
    }

    #[test]
    fn builds_core_arguments() {
        let client = ClaudeCode::new()
            .model("claude-sonnet-5-5")
            .permission_mode(PermissionMode::DontAsk)
            .allowed_tools(["Bash(git status)", "Read"])
            .tools(Vec::<String>::new());
        let args = client.args();
        assert!(has_pair(&args, "--output-format", "stream-json"));
        assert!(has_pair(&args, "--permission-prompts", "none"));
        assert!(has_pair(&args, "--model", "claude-sonnet-5-5"));
        assert!(has_pair(&args, "--permission-mode", "dontAsk"));
        assert!(has_pair(&args, "--allowedTools", "Bash(git status),Read"));
        assert!(has_pair(&args, "--tools", ""));
    }

    #[test]
    fn builds_session_arguments() {
        let client = ClaudeCode::new().resume("session-id").fork_session(true);
        let args = client.args();
        assert!(has_pair(&args, "--resume", "session-id"));
        assert!(args.iter().any(|arg| arg == "--fork-session"));
    }

    #[test]
    fn builds_permission_prompt_tool_arguments() {
        let client = ClaudeCode::new().permission_prompt_tool("mcp__permissions__allow");
        let args = client.args();
        assert!(has_pair(&args, "--permission-prompts", "host"));
        assert!(has_pair(
            &args,
            "--permission-prompt-tool",
            "mcp__permissions__allow"
        ));
    }

    #[test]
    fn builds_permission_prompt_mcp_arguments() {
        let prompt = PermissionPromptMcp::new("permissions-mcp", "approve")
            .arg("--stdio")
            .env("PERMISSION_TOKEN", "secret-token");
        let client = ClaudeCode::new().permission_prompt_mcp(prompt);
        let args = client.args();
        assert!(has_pair(&args, "--permission-prompts", "host"));
        assert!(has_pair(
            &args,
            "--permission-prompt-tool",
            "mcp__permissions__approve"
        ));
        let index = args
            .iter()
            .position(|arg| arg == "--mcp-config")
            .expect("mcp config is passed");
        let config: Value = serde_json::from_str(&args[index + 1]).unwrap();
        let server = &config["mcpServers"]["permissions"];
        assert_eq!(server["command"], "permissions-mcp");
        assert_eq!(server["args"][0], "--stdio");
        assert_eq!(server["env"]["PERMISSION_TOKEN"], "secret-token");
    }

    #[test]
    fn permission_prompt_mcp_supports_full_tool_names_and_custom_servers() {
        let prompt = PermissionPromptMcp::new("permissions-mcp", "mcp__guard__approve")
            .server("guard")
            .args(["--transport", "stdio"]);
        let client = ClaudeCode::new().permission_prompt_mcp(prompt);
        let args = client.args();
        assert!(has_pair(
            &args,
            "--permission-prompt-tool",
            "mcp__guard__approve"
        ));
    }

    #[test]
    fn permission_prompt_mcp_debug_redacts_env_values() {
        let prompt = PermissionPromptMcp::new("permissions-mcp", "approve")
            .env("PERMISSION_TOKEN", "secret-token");
        let debug = format!("{prompt:?}");
        assert!(debug.contains("PERMISSION_TOKEN"));
        assert!(!debug.contains("secret-token"));
    }

    #[test]
    fn parses_claude_version_output() {
        assert_eq!(
            parse_cli_version("2.1.332 (Claude Code)"),
            Some(("2.1.332".to_owned(), true))
        );
        assert_eq!(
            parse_cli_version("v2.1.331 (Claude Code)"),
            Some(("2.1.331".to_owned(), false))
        );
        assert_eq!(
            parse_cli_version("Claude Code 2.1.400"),
            Some(("2.1.400".to_owned(), true))
        );
        assert_eq!(
            parse_cli_version("2.1.332-beta.1"),
            Some(("2.1.332".to_owned(), true))
        );
        assert_eq!(parse_cli_version("2.1"), None);
        assert_eq!(parse_cli_version("no version here"), None);
    }

    #[test]
    fn compares_versions_numerically() {
        assert_eq!(version_parts("2.1.332"), Some((2, 1, 332)));
        assert!((2, 1, 332) >= version_parts("2.1.332").unwrap());
        assert!((2, 1, 400) >= version_parts("2.1.332").unwrap());
        assert!((2, 10, 0) >= version_parts("2.9.999").unwrap());
    }

    #[test]
    fn builds_mcp_arguments() {
        let client = ClaudeCode::new()
            .mcp_config(r#"{"mcpServers":{"notifyme":{"command":"notifyme-mcp"}}}"#)
            .strict_mcp_config(true)
            .settings("/tmp/settings.json")
            .setting_sources("user,project");
        let args = client.args();
        assert!(has_pair(
            &args,
            "--mcp-config",
            r#"{"mcpServers":{"notifyme":{"command":"notifyme-mcp"}}}"#
        ));
        assert!(args.iter().any(|arg| arg == "--strict-mcp-config"));
        assert!(has_pair(&args, "--settings", "/tmp/settings.json"));
        assert!(has_pair(&args, "--setting-sources", "user,project"));
    }
}
