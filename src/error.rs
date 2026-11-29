use std::path::PathBuf;
use std::process::ExitStatus;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to spawn claude: {0}")]
    Spawn(#[source] std::io::Error),
    #[error("claude CLI not found at {path}")]
    CliNotFound { path: PathBuf },
    #[error("could not parse Claude Code version from output {output:?}")]
    VersionParse { output: String },
    #[error("claude CLI {found} at {path} is older than the required {minimum}")]
    VersionTooOld {
        path: PathBuf,
        found: String,
        minimum: String,
    },
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid event JSON: {source}")]
    Json {
        line: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("claude did not respond within {0:?}")]
    Timeout(Duration),
    #[error("claude exited with status {status}: {stderr}")]
    Process { status: ExitStatus, stderr: String },
    #[error("claude produced no result event; stderr: {stderr}")]
    MissingResult { stderr: String },
}

impl Error {
    pub(crate) fn json(line: &str, source: serde_json::Error) -> Self {
        Self::Json {
            line: line.to_owned(),
            source,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
