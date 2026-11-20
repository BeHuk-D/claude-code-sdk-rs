#![cfg(unix)]

use std::path::Path;
use std::time::Duration;

use claude_code_sdk_rs::{ClaudeCode, Error, Event};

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
async fn caps_stderr_output() {
    let query = fake_cli("noisy").query("hi").await.unwrap();
    let turn = query.finish().await.unwrap();

    assert!(turn.stderr.len() < 66_000, "len: {}", turn.stderr.len());
    assert!(
        turn.stderr.contains("[stderr truncated"),
        "stderr does not mention truncation"
    );
}
