#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use claude_code_sdk_rs::{ClaudeCode, Error, Event, MINIMUM_CLAUDE_CODE_VERSION};

fn fake_cli(mode: &str) -> ClaudeCode {
    ClaudeCode::new()
        .bin(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/claude"))
        .env("FAKE_MODE", mode)
}

#[tokio::test]
async fn streams_events_and_returns_turn() {
    let mut query = fake_cli("stream").query("hi").await.unwrap();
    let mut text = String::new();
    while let Some(event) = query.next_event().await.unwrap() {
        if let Event::Assistant(assistant) = event {
            text.push_str(&assistant.message.text());
        }
    }
    let turn = query.finish().await.unwrap();

    assert_eq!(text, "hello");
    assert_eq!(turn.result.result.as_deref(), Some("hello"));
    assert_eq!(turn.session_id, "s1");
    assert!(turn.success);
    assert_eq!(turn.exit_code, Some(0));
}

#[tokio::test]
async fn delivers_prompt_over_stdin() {
    let query = fake_cli("prompt").query("secret prompt").await.unwrap();
    let turn = query.finish().await.unwrap();

    assert_eq!(turn.result.result.as_deref(), Some("secret prompt"));
}

#[tokio::test]
async fn reports_process_failure() {
    let query = fake_cli("fail").query("hi").await.unwrap();
    let error = query.finish().await.unwrap_err();

    match error {
        Error::Process { status, stderr } => {
            assert_eq!(status.code(), Some(3));
            assert!(stderr.contains("boom"), "stderr: {stderr}");
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[tokio::test]
async fn reports_missing_result() {
    let query = fake_cli("missing").query("hi").await.unwrap();
    let error = query.finish().await.unwrap_err();

    assert!(
        matches!(error, Error::MissingResult { .. }),
        "error: {error:?}"
    );
}

#[tokio::test]
async fn times_out_silent_process() {
    let query = fake_cli("silent")
        .timeout(Duration::from_millis(100))
        .query("hi")
        .await
        .unwrap();
    let error = query.finish().await.unwrap_err();

    assert!(matches!(error, Error::Timeout(_)), "error: {error:?}");
}

#[tokio::test]
async fn tolerant_stream_survives_malformed_known_event() {
    let mut query = fake_cli("tolerant").query("hi").await.unwrap();
    let mut events = Vec::new();
    while let Some(event) = query.next_event_tolerant().await.unwrap() {
        events.push(event);
    }
    let turn = query.finish().await.unwrap();

    assert!(matches!(events[0], Event::System(_)));
    match &events[1] {
        Event::Unknown(value) => {
            assert_eq!(value["type"], "assistant");
            assert_eq!(value["session_id"], "s1");
        }
        other => panic!("expected unknown event, got {other:?}"),
    }
    match &events[2] {
        Event::RateLimit(rate_limit) => {
            assert_eq!(
                rate_limit.rate_limit_info.as_ref().unwrap().status,
                "allowed_warning"
            );
        }
        other => panic!("expected rate limit event, got {other:?}"),
    }
    match &events[3] {
        Event::ToolProgress(progress) => {
            assert_eq!(progress.tool_name, "Bash");
            assert!(progress.heartbeat);
        }
        other => panic!("expected tool progress event, got {other:?}"),
    }
    assert_eq!(turn.result.result.as_deref(), Some("survived"));
}

#[tokio::test]
async fn tolerant_finish_ignores_malformed_known_event() {
    let query = fake_cli("tolerant").query("hi").await.unwrap();
    let turn = query.finish_tolerant().await.unwrap();

    assert_eq!(turn.result.result.as_deref(), Some("survived"));
    assert_eq!(turn.session_id, "s1");
}

#[tokio::test]
async fn strict_stream_fails_on_malformed_known_event() {
    let mut query = fake_cli("tolerant").query("hi").await.unwrap();
    query.next_event().await.unwrap();
    let error = query.next_event().await.unwrap_err();

    assert!(matches!(error, Error::Json { .. }), "error: {error:?}");
}

#[tokio::test]
async fn probes_cli_version() {
    let probe = fake_cli("version").probe().await.unwrap();

    assert_eq!(probe.version, MINIMUM_CLAUDE_CODE_VERSION);
    assert!(probe.meets_minimum);
    assert!(probe.path.ends_with("tests/fixtures/claude"));
}

#[tokio::test]
async fn rejects_old_cli_version() {
    let error = fake_cli("version")
        .env("FAKE_VERSION", "2.1.300")
        .probe()
        .await
        .unwrap_err();

    match error {
        Error::VersionTooOld { found, minimum, .. } => {
            assert_eq!(found, "2.1.300");
            assert_eq!(minimum, MINIMUM_CLAUDE_CODE_VERSION);
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[tokio::test]
async fn reports_missing_cli() {
    let path = PathBuf::from("/nonexistent/claude-code-sdk-test");
    let error = ClaudeCode::new().bin(&path).probe().await.unwrap_err();

    match error {
        Error::CliNotFound { path: missing } => assert_eq!(missing, path),
        other => panic!("unexpected error: {other:?}"),
    }
}

#[tokio::test]
async fn reports_unparseable_cli_version() {
    let error = fake_cli("version")
        .env("FAKE_VERSION", "not-a-version")
        .probe()
        .await
        .unwrap_err();

    assert!(
        matches!(error, Error::VersionParse { .. }),
        "error: {error:?}"
    );
}

#[tokio::test]
async fn caps_stderr_output() {
    let query = fake_cli("noisy").query("hi").await.unwrap();
    let turn = query.finish().await.unwrap();

    assert!(turn.stderr.len() < 66_000, "len: {}", turn.stderr.len());
    assert!(
        turn.stderr.contains("[stderr truncated"),
        "stderr does not mention truncation"
    );
}
