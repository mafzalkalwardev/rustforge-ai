//! MCP transports: streamable HTTP and stdio.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin};
use tokio::sync::{oneshot, Mutex};

use crate::error::AppError;
use crate::mcp::{initialize_params, JsonRpcRequest, JsonRpcResponse, McpToolInfo, McpTransport};

/// Timeout applied to a single MCP round trip.
const MCP_TIMEOUT: Duration = Duration::from_secs(90);

/// Map of pending MCP requests, keyed by the JSON-RPC request id.
type PendingRequests = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, AppError>>>>>;

/// Extract the JSON-RPC payload from an HTTP response body.
///
/// Streamable HTTP MCP servers may answer either with plain JSON or with a
/// `text/event-stream` body carrying a single `data:` frame.
fn extract_json(body: &str) -> Result<Value, AppError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(AppError::Tool("empty MCP response".to_string()));
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return serde_json::from_str(trimmed)
            .map_err(|err| AppError::Tool(format!("invalid MCP JSON: {err}")));
    }
    for line in trimmed.lines() {
        if let Some(payload) = line.strip_prefix("data:") {
            let payload = payload.trim();
            if payload.is_empty() {
                continue;
            }
            if let Ok(value) = serde_json::from_str::<Value>(payload) {
                return Ok(value);
            }
        }
    }
    Err(AppError::Tool(
        "MCP response did not contain a JSON-RPC payload".to_string(),
    ))
}

/// Unwrap a JSON-RPC envelope, turning protocol errors into [`AppError`].
fn unwrap_result(response: &JsonRpcResponse) -> Result<Value, AppError> {
    if let Some(error) = &response.error {
        return Err(AppError::Tool(format!(
            "MCP error {}: {}",
            error.code, error.message
        )));
    }
    Ok(response.result.clone().unwrap_or(Value::Null))
}

/// MCP client speaking streamable HTTP.
pub struct HttpMcpClient {
    http: reqwest::Client,
    url: String,
    headers: Vec<(String, String)>,
}

impl HttpMcpClient {
    /// Create a client for the given MCP endpoint.
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            http: reqwest::Client::builder()
                .timeout(MCP_TIMEOUT)
                .build()
                .unwrap_or_else(|_| reqwest::Client::new()),
            url: url.into(),
            headers: Vec::new(),
        }
    }

    /// Attach a static header (for example an API key) to every request.
    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    async fn rpc(&self, id: u64, method: &str, params: Option<Value>) -> Result<Value, AppError> {
        let payload = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id,
            method: method.to_string(),
            params,
        };

        let mut builder = self
            .http
            .post(&self.url)
            .json(&payload)
            .header("Accept", "application/json, text/event-stream");
        for (name, value) in &self.headers {
            builder = builder.header(name.as_str(), value.as_str());
        }

        let response = builder
            .send()
            .await
            .map_err(|err| AppError::Tool(format!("MCP request failed: {err}")))?;
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(AppError::Tool(format!(
                "MCP server returned {status}: {body}"
            )));
        }

        let value = extract_json(&body)?;
        let parsed: JsonRpcResponse = serde_json::from_value(value)
            .map_err(|err| AppError::Tool(format!("invalid MCP response: {err}")))?;
        unwrap_result(&parsed)
    }
}

#[async_trait]
impl McpTransport for HttpMcpClient {
    async fn initialize(&self) -> Result<Value, AppError> {
        self.rpc(1, "initialize", Some(initialize_params())).await
    }

    async fn list_tools(&self) -> Result<Vec<McpToolInfo>, AppError> {
        let result = self.rpc(2, "tools/list", Some(json!({}))).await?;
        let tools = result
            .get("tools")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let parsed: Vec<McpToolInfo> = tools
            .into_iter()
            .filter_map(|tool| serde_json::from_value(tool).ok())
            .collect();
        Ok(parsed)
    }

    async fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, AppError> {
        self.rpc(
            3,
            "tools/call",
            Some(json!({ "name": name, "arguments": arguments })),
        )
        .await
    }

    fn describe(&self) -> String {
        format!("http mcp server at {}", self.url)
    }
}

struct StdioHandle {
    stdin: Mutex<ChildStdin>,
    /// Kept alive so the child is reaped (and killed) with the client.
    _child: Child,
}

/// MCP client that talks to a locally spawned MCP server over stdio.
pub struct StdioMcpClient {
    command: String,
    args: Vec<String>,
    envs: Vec<(String, String)>,
    handle: Mutex<Option<StdioHandle>>,
    pending: PendingRequests,
    next_id: AtomicU64,
}

impl StdioMcpClient {
    /// Create a client for a command that should speak MCP over stdio.
    pub fn new(command: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            command: command.into(),
            args,
            envs: Vec::new(),
            handle: Mutex::new(None),
            pending: Arc::new(Mutex::new(HashMap::new())),
            next_id: AtomicU64::new(1),
        }
    }

    /// Add an environment variable for the spawned server.
    pub fn with_env(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.envs.push((name.into(), value.into()));
        self
    }

    async fn ensure_started(&self) -> Result<(), AppError> {
        let mut guard = self.handle.lock().await;
        if guard.is_some() {
            return Ok(());
        }

        let mut command = tokio::process::Command::new(&self.command);
        command
            .args(&self.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        for (name, value) in &self.envs {
            command.env(name, value);
        }

        let mut child: Child = command.spawn().map_err(|err| {
            AppError::Tool(format!(
                "failed to start MCP server '{}': {err}",
                self.command
            ))
        })?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AppError::Tool("MCP server stdout is not available".to_string()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| AppError::Tool("MCP server stdin is not available".to_string()))?;

        // The stdout reader above keeps the process output flowing; the child
        // itself is stored in the handle so that it is killed on drop.
        let pending = Arc::clone(&self.pending);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            loop {
                match lines.next_line().await {
                    Ok(Some(line)) => {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
                            continue;
                        };
                        let Some(id) = value.get("id").and_then(Value::as_u64) else {
                            continue;
                        };
                        let sender = pending.lock().await.remove(&id);
                        if let Some(sender) = sender {
                            let outcome = match serde_json::from_value::<JsonRpcResponse>(value) {
                                Ok(response) => match response.error {
                                    Some(error) => Err(AppError::Tool(format!(
                                        "MCP error {}: {}",
                                        error.code, error.message
                                    ))),
                                    None => Ok(response.result.unwrap_or(Value::Null)),
                                },
                                Err(err) => {
                                    Err(AppError::Tool(format!("invalid MCP response: {err}")))
                                }
                            };
                            let _ = sender.send(outcome);
                        }
                    }
                    Ok(None) => break,
                    Err(_) => break,
                }
            }
        });

        *guard = Some(StdioHandle {
            stdin: Mutex::new(stdin),
            _child: child,
        });
        Ok(())
    }
}

#[async_trait]
impl McpTransport for StdioMcpClient {
    async fn initialize(&self) -> Result<Value, AppError> {
        self.ensure_started().await?;
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().await.insert(id, sender);

        let payload = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id,
            method: "initialize".to_string(),
            params: Some(initialize_params()),
        };
        self.write_line(&payload).await?;

        match tokio::time::timeout(MCP_TIMEOUT, receiver).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(AppError::Tool(
                "MCP connection closed unexpectedly".to_string(),
            )),
            Err(_) => Err(AppError::Tool("MCP request timed out".to_string())),
        }
    }

    async fn list_tools(&self) -> Result<Vec<McpToolInfo>, AppError> {
        self.ensure_started().await?;
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().await.insert(id, sender);

        let payload = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id,
            method: "tools/list".to_string(),
            params: Some(json!({})),
        };
        self.write_line(&payload).await?;

        let result = match tokio::time::timeout(MCP_TIMEOUT, receiver).await {
            Ok(Ok(result)) => result?,
            Ok(Err(_)) => {
                return Err(AppError::Tool(
                    "MCP connection closed unexpectedly".to_string(),
                ))
            }
            Err(_) => return Err(AppError::Tool("MCP request timed out".to_string())),
        };

        let tools = result
            .get("tools")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(tools
            .into_iter()
            .filter_map(|tool| serde_json::from_value(tool).ok())
            .collect())
    }

    async fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, AppError> {
        self.ensure_started().await?;
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().await.insert(id, sender);

        let payload = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id,
            method: "tools/call".to_string(),
            params: Some(json!({ "name": name, "arguments": arguments })),
        };
        self.write_line(&payload).await?;

        match tokio::time::timeout(MCP_TIMEOUT, receiver).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(AppError::Tool(
                "MCP connection closed unexpectedly".to_string(),
            )),
            Err(_) => Err(AppError::Tool("MCP request timed out".to_string())),
        }
    }

    fn describe(&self) -> String {
        format!("stdio mcp server '{}'", self.command)
    }
}

impl StdioMcpClient {
    async fn write_line(&self, payload: &JsonRpcRequest) -> Result<(), AppError> {
        let mut line =
            serde_json::to_string(payload).map_err(|err| AppError::Tool(err.to_string()))?;
        line.push('\n');

        let guard = self.handle.lock().await;
        let handle = guard
            .as_ref()
            .ok_or_else(|| AppError::Tool("MCP server is not running".to_string()))?;
        let mut stdin = handle.stdin.lock().await;
        stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|err| AppError::Tool(format!("failed to write to MCP server: {err}")))?;
        stdin
            .flush()
            .await
            .map_err(|err| AppError::Tool(format!("failed to flush MCP server stdin: {err}")))?;
        Ok(())
    }
}
