use claude_code_sdk_rs::ClaudeCode;

#[tokio::test]
#[ignore]
async fn live_probe_reports_supported_version() {
    let probe = ClaudeCode::new().probe().await.unwrap();

    assert!(probe.meets_minimum, "found {}", probe.version);
}

#[tokio::test]
#[ignore]
async fn live_query_and_resume() {
    let client = ClaudeCode::new();

    let first = client
        .query("Remember the secret word: pineapple. Reply with exactly OK.")
        .await
        .unwrap();
    let turn = first.finish().await.unwrap();
    assert!(!turn.result.is_error);

    let session = client.session(turn.session_id);
    let second = session
        .send("What was the secret word? Reply with just the word.")
        .await
        .unwrap();
    let turn = second.finish().await.unwrap();
    assert_eq!(turn.result.result.as_deref(), Some("pineapple"));
}
