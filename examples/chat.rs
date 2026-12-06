use sdk_claude_code::ClaudeCode;

#[tokio::main]
async fn main() -> sdk_claude_code::Result<()> {
    let client = ClaudeCode::new();

    let first = client
        .query("Remember the secret word: pineapple. Reply with exactly OK.")
        .await?;
    let turn = first.finish().await?;
    println!(
        "assistant: {}",
        turn.result.result.as_deref().unwrap_or_default()
    );

    let session = client.session(turn.session_id);
    let second = session
        .send("What was the secret word? Reply with just the word.")
        .await?;
    let turn = second.finish().await?;
    println!(
        "assistant: {}",
        turn.result.result.as_deref().unwrap_or_default()
    );
    println!("session_id: {}", session.id());
    Ok(())
}
