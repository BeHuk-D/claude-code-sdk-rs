# claude-code-sdk-rs

[![CI](https://github.com/BeHuk-D/claude-code-sdk-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/BeHuk-D/claude-code-sdk-rs/actions/workflows/ci.yml)

Async Rust client for the [Claude Code](https://docs.claude.com/en/docs/claude-code) CLI. It spawns `claude --print --output-format stream-json`, exposes typed events, incremental streaming deltas, and multi-turn sessions through `--resume`.

## Requirements

- Rust 1.85+ (edition 2024)
- Claude Code CLI on `PATH`, or a custom path via `.bin(...)` / `CLAUDE_CODE_BIN`
- Tested against Claude Code 2.1.329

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

`Event` also exposes `thinking_delta()` and `partial_json()` (tool input), plus typed `System`, `Assistant`, `User`, `Result`, and raw `Unknown` variants. Unrecognized content blocks are preserved as `ContentBlock::Other(Value)`.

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
let client = ClaudeCode::new()
    .mcp_config(r#"{"mcpServers":{"permissions":{"command":"permissions-mcp"}}}"#)
    .permission_prompt_tool("mcp__permissions__approve");
```

This passes `--permission-prompts host` together with `--permission-prompt-tool`. The host control protocol itself is not implemented, so `host` without a permission tool is deliberately not exposed.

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

`Error` distinguishes spawn failures, I/O, malformed event JSON (with the offending line), timeouts, non-zero exits (with stderr), and a missing result event.

`ClaudeCode::timeout(Duration)` bounds each stdout read and the process-exit wait. Cancellation is explicit:

```rust
query.cancel().await?;
```

stderr is buffered up to the last 64 KiB and returned in `Turn::stderr`. Every turn also reports `Turn::success` and `Turn::exit_code`.

## Limitations

- One CLI process per turn; there is no `--input-format stream-json` mode, so no interactive interrupts or in-process MCP servers.
- Host-answered permission prompts (the SDK control protocol) are not implemented.
- Event parsing is strict: an event whose shape does not match the typed struct fails the stream with `Error::Json` (the raw line is included; parsing can be resumed with `Event::parse`).

## Testing

```bash
cargo test                 # unit tests + fake-CLI integration tests
cargo test -- --ignored    # live tests against the real CLI (needs auth)
```

Integration tests set `CLAUDE_CODE_BIN` indirectly through `.bin(...)` and never call the API.

## License

[MIT](LICENSE) © BeHuk-D
