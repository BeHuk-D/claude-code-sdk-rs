<p align="center">
  <img src="./icon_256x256.png" alt="Описание" width="256">
</p>

<h1 align="center"> claude-code-sdk-rs </h1>


<p align="center">
  <a href="https://github.com/BeHuk-D/claude-code-sdk-rs/actions"><img alt="CI" src="https://shieldcn.dev/github/BeHuk-D/claude-code-sdk-rs/ci.svg?logo=github" /></a>
  <a href="https://github.com/BeHuk-D/claude-code-sdk-rs"><img alt="stars" src="https://shieldcn.dev/github/BeHuk-D/claude-code-sdk-rs/stars.svg?color=fd5014&amp;labelColor=fd5014&amp;valueColor=ffffff&amp;labelTextColor=ffffff" /></a>
  <a href="https://crates.io/crates/sdk-claude-code"><img alt="version" src="https://shieldcn.dev/crates/sdk-claude-code.svg" /></a>
</p>

Async Rust client for the [Claude Code](https://docs.claude.com/en/docs/claude-code) CLI. It spawns `claude --print --output-format stream-json`, exposes typed events, incremental streaming deltas, and multi-turn sessions through `--resume`.

This is an unofficial, community-built SDK. It is not affiliated with or endorsed by Anthropic.

## Requirements

- Rust 1.85+ (edition 2024)
- Claude Code CLI on `PATH`, or a custom path via `.bin(...)` / `CLAUDE_CODE_BIN`
- Claude Code CLI 2.1.332 or newer; tested against 2.1.332

## Installation

```toml
[dependencies]
claude-code-sdk-rs = { git = "https://github.com/BeHuk-D/claude-code-sdk-rs" }
```

## Quick start

```rust
use claude_code_sdk_rs::ClaudeCode;

#[tokio::main]
async fn main() -> claude_code_sdk_rs::Result<()> {
    let turn = ClaudeCode::new()
        .query("Say hello in one short sentence.")
        .await?
        .finish()
        .await?;

    println!(
        "{}",
        turn.result.result.as_deref().unwrap_or_default()
    );
    Ok(())
}
```

## Streaming

Enable partial messages to receive `content_block_delta` events as the model writes:

```rust
use claude_code_sdk_rs::{ClaudeCode, Event};

let mut query = ClaudeCode::new()
    .include_partial_messages(true)
    .query("Say hello.")
    .await?;

while let Some(event) = query.next_event().await? {
    if let Event::Stream(stream) = event {
        if let Some(text) = stream.text_delta() {
            print!("{text}");
        }
    }
}

let turn = query.finish().await?;
```

`Event` also exposes `thinking_delta()` and `partial_json()` (tool input), plus typed `System`, `Assistant`, `User`, `Result`, `RateLimit`, `ToolProgress`, and raw `Unknown` variants. Unrecognized content blocks are preserved as `ContentBlock::Other(Value)`.

`RateLimitEvent` carries `rate_limit_info` (`status`, `resets_at`, `utilization`, `error_code`, `overage_enabled`, and related flags). `ToolProgressEvent` carries the tool name, elapsed seconds, heartbeat, and subagent retry details. `SystemEvent::payload()` returns a `SystemPayload` for `init`, `compact_boundary`, `status`, `api_retry`, `hook_response`, and `permission_denied`, and returns `SystemPayload::Other` with the full raw payload for any other subtype.

## Tolerant event parsing

`Event::parse` and `Query::next_event` are strict: a known event with a changed shape fails the stream with `Error::Json`. The tolerant path keeps the stream alive by returning `Event::Unknown(raw)` for those lines while still rejecting invalid JSON:

```rust
let mut query = ClaudeCode::new().query("Say hello.").await?;

while let Some(event) = query.next_event_tolerant().await? {
    match event {
        Event::RateLimit(rate_limit) => println!("{:?}", rate_limit.rate_limit_info),
        Event::Unknown(raw) => eprintln!("unknown event: {raw}"),
        _ => {}
    }
}

let turn = query.finish().await?;
```

Use `finish_tolerant()` when the whole turn should be drained tolerantly. Unknown event types and unknown `system` subtypes are preserved as raw payloads in both modes.

## Multi-turn sessions

```rust
let client = ClaudeCode::new();

let turn = client
    .query("Remember the secret word: pineapple.")
    .await?
    .finish()
    .await?;

let session = client.session(turn.session_id);
let reply = session.send("What was the secret word?").await?.finish().await?;

println!(
    "{} ({})",
    reply.result.result.as_deref().unwrap_or_default(),
    session.id()
);
```

Each turn is a separate CLI process resumed with `--resume`. `Session` tracks the current id, including ids returned by `--fork-session`.

## Permission prompts

By default every invocation passes `--permission-prompts none`: tools that would require a prompt are denied automatically and reported in `ResultMessage::permission_denials`.

To have an MCP permission tool answer prompts instead:

```rust
use claude_code_sdk_rs::{ClaudeCode, PermissionPromptMcp};

let prompt = PermissionPromptMcp::new("permissions-mcp", "approve")
    .arg("--stdio")
    .env("PERMISSION_TOKEN", std::env::var("PERMISSION_TOKEN").unwrap_or_default());

let client = ClaudeCode::new().permission_prompt_mcp(prompt);
```

This passes `--permission-prompts host`, `--permission-prompt-tool mcp__permissions__approve`, and an `--mcp-config` JSON value for `permissions-mcp`. Use `.server(name)` to change the MCP server name and `.args([...])` for a full argument list. A full tool name such as `mcp__guard__approve` is passed through unchanged. `PermissionPromptMcp`'s `Debug` output lists env variable names but never their values.

The lower-level path remains available when the config already exists:

```rust
let client = ClaudeCode::new()
    .mcp_config(r#"{"mcpServers":{"permissions":{"command":"permissions-mcp"}}}"#)
    .permission_prompt_tool("mcp__permissions__approve");
```

The host control protocol itself is not implemented, so `host` without a permission tool is deliberately not exposed.

## CLI version probe

`ClaudeCode::probe()` runs `<bin> --version` and parses output such as `2.1.332 (Claude Code)`:

```rust
let probe = ClaudeCode::new().probe().await?;
println!("{} at {}", probe.version, probe.path.display());
```

It returns `ClaudeProbe { path, version, meets_minimum }` and requires the minimum supported version (`MINIMUM_CLAUDE_CODE_VERSION`, currently `2.1.332`). A missing binary returns `Error::CliNotFound`, unparseable output returns `Error::VersionParse`, and an older CLI returns `Error::VersionTooOld` with the found and required versions.

## Configuration

All builder methods map to CLI flags; call `ClaudeCode::args()` to inspect the exact command line.

| Builder | CLI flag |
| --- | --- |
| `.bin(path)` | binary to spawn |
| `.model(name)` | `--model` |
| `.fallback_model(name)` | `--fallback-model` |
| `.effort(Effort)` | `--effort` |
| `.system_prompt(text)` | `--system-prompt` |
| `.append_system_prompt(text)` | `--append-system-prompt` |
| `.cwd(dir)` | working directory |
| `.add_dir(dir)` | `--add-dir` |
| `.allowed_tools([...])` | `--allowedTools` |
| `.disallowed_tools([...])` | `--disallowedTools` |
| `.tools([...])` | `--tools` |
| `.permission_mode(PermissionMode)` | `--permission-mode` |
| `.permission_prompt_tool(tool)` | `--permission-prompts host` + `--permission-prompt-tool` |
| `.permission_prompt_mcp(PermissionPromptMcp)` | `--permission-prompts host` + `--permission-prompt-tool` + `--mcp-config` |
| `.mcp_config(json_or_path)` | `--mcp-config` |
| `.strict_mcp_config(bool)` | `--strict-mcp-config` |
| `.settings(json_or_path)` | `--settings` |
| `.setting_sources(sources)` | `--setting-sources` |
| `.resume(session_id)` | `--resume` |
| `.session_id(uuid)` | `--session-id` |
| `.fork_session(bool)` | `--fork-session` |
| `.include_partial_messages(bool)` | `--include-partial-messages` |
| `.include_hook_events(bool)` | `--include-hook-events` |
| `.verbose(bool)` | `--verbose` (on by default, required by `stream-json`) |
| `.no_session_persistence(bool)` | `--no-session-persistence` |
| `.bare(bool)` | `--bare` |
| `.max_budget_usd(f64)` | `--max-budget-usd` |
| `.json_schema(schema)` | `--json-schema` |
| `.extra_arg(arg)` | appended verbatim |
| `.env(key, value)` / `.env_remove(key)` | process environment |
| `.timeout(Duration)` | SDK-side timeout |

`--session-id` requires a valid UUID; it is passed through unchanged.

## Errors and timeouts

`Error` distinguishes spawn failures, a missing CLI, unparseable or too-old CLI versions, I/O, malformed event JSON (with the offending line), timeouts, non-zero exits (with stderr), and a missing result event. In tolerant mode only invalid JSON is an error; malformed known events come back as `Event::Unknown`.

`ClaudeCode::timeout(Duration)` bounds each stdout read and the process-exit wait. Cancellation is explicit:

```rust
query.cancel().await?;
```

stderr is buffered up to the last 64 KiB and returned in `Turn::stderr`. Every turn also reports `Turn::success` and `Turn::exit_code`.

## Limitations

- One CLI process per turn; there is no `--input-format stream-json` mode, so no interactive interrupts or in-process MCP servers.
- Host-answered permission prompts (the SDK control protocol) are not implemented; use an MCP permission tool.
- `Event::parse` and `Query::next_event` stay strict for compatibility: an event whose shape does not match the typed struct fails the stream with `Error::Json`. Use `Event::parse_tolerant`, `Query::next_event_tolerant`, or `Query::finish_tolerant` to keep going with `Event::Unknown` instead.

## Testing

```bash
cargo test                 # unit tests + fake-CLI integration tests
cargo test -- --ignored    # live tests against the real CLI (needs auth)
```

Integration tests set `CLAUDE_CODE_BIN` indirectly through `.bin(...)` and never call the API.

## License

[MIT](LICENSE) © BeHuk-D
