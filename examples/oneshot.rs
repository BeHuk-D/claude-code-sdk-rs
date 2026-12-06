use std::io::Write;

use sdk_claude_code::{ClaudeCode, Event};

#[tokio::main]
async fn main() -> sdk_claude_code::Result<()> {
    let client = ClaudeCode::new().include_partial_messages(true);
    let mut query = client.query("Say hello in one short sentence.").await?;

    while let Some(event) = query.next_event().await? {
        if let Event::Stream(stream) = event {
            if let Some(text) = stream.text_delta() {
                print!("{text}");
                std::io::stdout().flush().ok();
            }
        }
    }
    println!();

    let turn = query.finish().await?;
    println!("session_id: {}", turn.session_id);
    if let Some(cost) = turn.result.total_cost_usd {
        println!("cost_usd: {cost:.6}");
    }
    Ok(())
}
