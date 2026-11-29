use std::collections::VecDeque;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, ChildStdout};
use tokio::task::JoinHandle;

use crate::Error;
use crate::client::ClaudeCode;
use crate::events::{Event, ResultMessage};

const STDERR_LIMIT: usize = 64 * 1024;

#[derive(Default)]
struct StderrBuffer {
    data: VecDeque<u8>,
    truncated: bool,
}

impl StderrBuffer {
    fn push(&mut self, chunk: &[u8]) {
        if chunk.len() >= STDERR_LIMIT {
            self.data.clear();
            self.data
                .extend(chunk[chunk.len() - STDERR_LIMIT..].iter().copied());
            self.truncated = true;
            return;
        }
        self.data.extend(chunk.iter().copied());
        while self.data.len() > STDERR_LIMIT {
            self.data.pop_front();
            self.truncated = true;
        }
    }

    fn push_note(&mut self, message: &str) {
        self.push(format!("[sdk] {message}\n").as_bytes());
    }

    fn snapshot(&mut self) -> String {
        let text = String::from_utf8_lossy(self.data.make_contiguous()).into_owned();
        if self.truncated {
            format!("[stderr truncated to last {STDERR_LIMIT} bytes]\n{text}")
        } else {
            text
        }
    }
}

pub struct Query {
    child: Child,
    stdout: BufReader<ChildStdout>,
    stderr: Arc<Mutex<StderrBuffer>>,
    stderr_task: JoinHandle<()>,
    stdin_task: Option<JoinHandle<()>>,
    session_id: Option<String>,
    session_sink: Option<Arc<Mutex<String>>>,
    result: Option<ResultMessage>,
    timeout: Option<Duration>,
}

impl Query {
    pub(crate) fn new(
        mut child: Child,
        prompt: String,
        timeout: Option<Duration>,
        session_sink: Option<Arc<Mutex<String>>>,
    ) -> Self {
        let stdout = child.stdout.take().expect("stdout is piped");
        let mut stderr = child.stderr.take().expect("stderr is piped");
        let stderr_buffer = Arc::new(Mutex::new(StderrBuffer::default()));

        let reader_buffer = Arc::clone(&stderr_buffer);
        let stderr_task = tokio::spawn(async move {
            let mut chunk = [0u8; 8192];
            loop {
                match stderr.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(count) => reader_buffer.lock().unwrap().push(&chunk[..count]),
                }
            }
        });

        let stdin_task = child.stdin.take().map(|mut stdin| {
            let writer_buffer = Arc::clone(&stderr_buffer);
            tokio::spawn(async move {
                use tokio::io::AsyncWriteExt;
                let failed = match stdin.write_all(prompt.as_bytes()).await {
                    Ok(()) => stdin.shutdown().await.err(),
                    Err(err) => Some(err),
                };
                if let Some(err) = failed {
                    writer_buffer
                        .lock()
                        .unwrap()
                        .push_note(&format!("failed to write prompt to stdin: {err}"));
                }
            })
        });

        Self {
            child,
            stdout: BufReader::new(stdout),
            stderr: stderr_buffer,
            stderr_task,
            stdin_task,
            session_id: None,
            session_sink,
            result: None,
            timeout,
        }
    }

    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    pub async fn next_event(&mut self) -> crate::Result<Option<Event>> {
        self.read_event(false).await
    }

    pub async fn next_event_tolerant(&mut self) -> crate::Result<Option<Event>> {
        self.read_event(true).await
    }

    async fn read_event(&mut self, tolerant: bool) -> crate::Result<Option<Event>> {
        let limit = self.timeout;
        loop {
            let mut line = String::new();
            if timed(limit, self.stdout.read_line(&mut line)).await? == 0 {
                return Ok(None);
            }
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let event = if tolerant {
                Event::parse_tolerant(line)?
            } else {
                Event::parse(line)?
            };
            if self.session_id.is_none() {
                self.session_id = event.session_id().map(str::to_owned);
            }
            if let Event::Result(result) = &event {
                self.result = Some((**result).clone());
                if let Some(sink) = &self.session_sink {
                    *sink.lock().unwrap() = result.session_id.clone();
                }
            }
            return Ok(Some(event));
        }
    }

    pub async fn finish(self) -> crate::Result<Turn> {
        self.finish_with(false).await
    }

    pub async fn finish_tolerant(self) -> crate::Result<Turn> {
        self.finish_with(true).await
    }

    async fn finish_with(mut self, tolerant: bool) -> crate::Result<Turn> {
        loop {
            let event = if tolerant {
                self.next_event_tolerant().await?
            } else {
                self.next_event().await?
            };
            if event.is_none() {
                break;
            }
        }
        let limit = self.timeout;
        let status = timed(limit, self.child.wait()).await?;
        if let Some(task) = self.stdin_task.take() {
            wait_quietly(limit, task).await;
        }
        wait_quietly(limit, &mut self.stderr_task).await;
        let stderr = self.stderr.lock().unwrap().snapshot();
        let success = status.success();
        let exit_code = status.code();
        if let Some(result) = self.result.take() {
            return Ok(Turn {
                session_id: result.session_id.clone(),
                result,
                stderr,
                success,
                exit_code,
            });
        }
        if !success {
            return Err(Error::Process { status, stderr });
        }
        Err(Error::MissingResult { stderr })
    }

    pub async fn cancel(&mut self) -> crate::Result<()> {
        self.child.kill().await?;
        Ok(())
    }
}

async fn timed<T>(
    limit: Option<Duration>,
    future: impl Future<Output = std::io::Result<T>>,
) -> crate::Result<T> {
    let result = match limit {
        Some(limit) => tokio::time::timeout(limit, future)
            .await
            .map_err(|_| Error::Timeout(limit))?,
        None => future.await,
    };
    result.map_err(Error::Io)
}

async fn wait_quietly<F: Future>(limit: Option<Duration>, future: F) {
    match limit {
        Some(limit) => {
            let _ = tokio::time::timeout(limit, future).await;
        }
        None => {
            let _ = future.await;
        }
    }
}

#[derive(Debug, Clone)]
pub struct Turn {
    pub session_id: String,
    pub result: ResultMessage,
    pub stderr: String,
    pub success: bool,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct Session {
    client: ClaudeCode,
    id: Arc<Mutex<String>>,
}

impl Session {
    pub(crate) fn new(client: ClaudeCode, id: String) -> Self {
        Self {
            client,
            id: Arc::new(Mutex::new(id)),
        }
    }

    pub fn id(&self) -> String {
        self.id.lock().unwrap().clone()
    }

    pub async fn send(&self, prompt: impl Into<String>) -> crate::Result<Query> {
        let client = self.client.clone().resume(self.id());
        client
            .spawn_query(prompt.into(), Some(Arc::clone(&self.id)))
            .await
    }
}
