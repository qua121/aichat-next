//! Tools from servers that speak the Model Context Protocol (MCP).
//!
//! A server is a program that talks JSON-RPC on its standard input and output, or an
//! address ("streamable HTTP"). It is only started when one of its tools is in use.

use crate::{
    config::{GlobalConfig, RoleLike},
    function::FunctionDeclaration,
    utils::*,
};

use anyhow::{anyhow, bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::StreamExt;
use indexmap::IndexMap;
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    process::Stdio,
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{oneshot, watch},
    time::timeout,
};

/// The newest version that this client knows. A server answers with the one it wants to use.
const PROTOCOL_VERSION: &str = "2025-11-25";

const NAME_PREFIX: &str = "mcp__";

/// Providers accept names of up to 64 letters, digits, "_" and "-".
const MAX_NAME_LENGTH: usize = 64;

/// What a server sees of our environment. The rest can contain API keys.
const PASSED_VARIABLES: &[&str] = &[
    "HOME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "LOGNAME",
    "PATH",
    "SHELL",
    "TERM",
    "TMPDIR",
    "TZ",
    "USER",
    "XDG_CACHE_HOME",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_RUNTIME_DIR",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "ALL_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "all_proxy",
    "CURL_CA_BUNDLE",
    "NODE_EXTRA_CA_CERTS",
    "REQUESTS_CA_BUNDLE",
    "SSL_CERT_DIR",
    "SSL_CERT_FILE",
    // Windows
    "APPDATA",
    "COMSPEC",
    "HOMEDRIVE",
    "HOMEPATH",
    "LOCALAPPDATA",
    "PATHEXT",
    "PROCESSOR_ARCHITECTURE",
    "PROGRAMFILES",
    "SYSTEMDRIVE",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "USERNAME",
    "USERPROFILE",
];

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct McpServerConfig {
    /// The program to start, with its arguments and additional environment variables
    pub command: Option<String>,
    pub args: Vec<String>,
    pub env: IndexMap<String, String>,
    /// or the address of the server, with additional headers
    pub url: Option<String>,
    pub headers: IndexMap<String, String>,
    /// Whether to ask before a tool is used. By default only if the server does not say
    /// that the tool just reads.
    pub confirm: Option<bool>,
    /// How many seconds to wait for an answer
    pub timeout: u64,
    pub disabled: bool,
}

impl Default for McpServerConfig {
    fn default() -> Self {
        Self {
            command: None,
            args: vec![],
            env: Default::default(),
            url: None,
            headers: Default::default(),
            confirm: None,
            timeout: 60,
            disabled: false,
        }
    }
}

/// Where a declared function comes from
#[derive(Debug, Clone, PartialEq)]
pub struct McpTool {
    pub server: String,
    pub name: String,
    pub read_only: bool,
}

/// The servers that were started, and the answers of the user
#[derive(Default)]
pub struct McpState {
    clients: Mutex<HashMap<String, Option<Arc<McpClient>>>>,
    always_allowed: Mutex<HashSet<String>>,
}

impl std::fmt::Debug for McpState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("McpState")
    }
}

impl McpState {
    /// Ends all servers.
    pub async fn stop(&self) {
        let clients: Vec<_> = self.clients.lock().drain().filter_map(|v| v.1).collect();
        futures_util::future::join_all(clients.iter().map(|client| async move {
            if let Transport::Stdio(stdio) = &client.transport {
                stdio.stop().await;
            }
        }))
        .await;
    }
}

/// Starts the servers whose tools the role uses, unless they are running, and adds
/// their tools to the functions. Servers that fail are reported once and left out.
pub async fn load_mcp_tools(
    config: &GlobalConfig,
    role: &impl RoleLike,
    abort_signal: AbortSignal,
) -> Result<()> {
    let servers: Vec<(String, McpServerConfig)> = {
        let config = config.read();
        if !config.function_calling || config.mcp_servers.is_empty() {
            return Ok(());
        }
        let Some(use_tools) = role.use_tools() else {
            return Ok(());
        };
        let clients = config.mcp.clients.lock();
        config
            .mcp_servers
            .iter()
            .filter(|(name, server)| {
                !server.disabled
                    && !clients.contains_key(*name)
                    && uses_server(&use_tools, &config.mapping_tools, name)
            })
            .map(|(name, server)| (name.clone(), server.clone()))
            .collect()
    };
    if servers.is_empty() {
        return Ok(());
    }
    let names: Vec<&str> = servers.iter().map(|(name, _)| name.as_str()).collect();
    let message = format!("Starting {}", names.join(", "));
    let started = abortable_run_with_spinner(
        async {
            Ok(futures_util::future::join_all(
                servers
                    .iter()
                    .map(|(name, server)| start_server(name, server)),
            )
            .await)
        },
        &message,
        abort_signal,
    )
    .await?;
    for ((name, _), result) in servers.iter().zip(started) {
        let client = match result {
            Ok((client, declarations)) => {
                config.write().functions.extend(declarations);
                Some(Arc::new(client))
            }
            Err(err) => {
                eprintln!(
                    "{}",
                    warning_text(&format!(
                        "The MCP server '{name}' is not available: {err:#}"
                    ))
                );
                None
            }
        };
        config
            .read()
            .mcp
            .clients
            .lock()
            .insert(name.clone(), client);
    }
    Ok(())
}

/// `use_tools` is a list of tools, of aliases for tools, and of servers.
fn uses_server(use_tools: &str, aliases: &IndexMap<String, String>, server: &str) -> bool {
    let prefix = format!("{}__", server_prefix(server));
    use_tools.split(',').map(|v| v.trim()).any(|item| {
        item == "all"
            || item == server
            || item.starts_with(&prefix)
            || aliases.get(item).is_some_and(|v| {
                v.split(',')
                    .map(|v| v.trim())
                    .any(|v| v == server || v.starts_with(&prefix))
            })
    })
}

async fn start_server(
    name: &str,
    config: &McpServerConfig,
) -> Result<(McpClient, Vec<FunctionDeclaration>)> {
    let client = McpClient::connect(config).await?;
    let tools = client.list_tools().await?;
    let declarations = tools
        .iter()
        .filter_map(|tool| declare_tool(name, tool))
        .collect();
    Ok((client, declarations))
}

fn server_prefix(server: &str) -> String {
    format!("{NAME_PREFIX}{}", valid_name(server))
}

fn valid_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn declare_tool(server: &str, tool: &Value) -> Option<FunctionDeclaration> {
    let tool_name = tool["name"].as_str()?;
    let mut name = format!("{}__{}", server_prefix(server), valid_name(tool_name));
    if name.len() > MAX_NAME_LENGTH {
        // Keep it unique
        let hash = sha256(&name);
        name.truncate(MAX_NAME_LENGTH - 9);
        name = format!("{name}_{}", &hash[..8]);
    }
    let mut parameters = tool["inputSchema"].clone();
    if !parameters.is_object() {
        parameters = json!({});
    }
    // Some providers insist on these two.
    parameters["type"] = "object".into();
    if !parameters["properties"].is_object() {
        parameters["properties"] = json!({});
    }
    let description = tool["description"]
        .as_str()
        .or_else(|| tool["title"].as_str());
    Some(FunctionDeclaration {
        name,
        description: description.unwrap_or_default().to_string(),
        parameters,
        agent: false,
        mcp: Some(McpTool {
            server: server.to_string(),
            name: tool_name.to_string(),
            read_only: tool["annotations"]["readOnlyHint"].as_bool() == Some(true),
        }),
    })
}

/// Uses a tool, after asking the user if that is necessary.
pub async fn call_mcp_tool(
    config: &GlobalConfig,
    name: &str,
    tool: &McpTool,
    arguments: Value,
) -> Result<Value> {
    let (client, confirm, allowed) = {
        let config = config.read();
        let client = config
            .mcp
            .clients
            .lock()
            .get(&tool.server)
            .cloned()
            .flatten();
        let confirm = config
            .mcp_servers
            .get(&tool.server)
            .and_then(|v| v.confirm)
            .unwrap_or(!tool.read_only);
        let allowed = config.mcp.always_allowed.lock().contains(name);
        (client, confirm, allowed)
    };
    let client =
        client.ok_or_else(|| anyhow!("The MCP server '{}' is not running", tool.server))?;
    let call = format!("Call {name} {arguments}");
    if !confirm || allowed {
        if *IS_STDOUT_TERMINAL {
            println!("{}", dimmed_text(&call));
        }
    } else if !*IS_STDOUT_TERMINAL || !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        let message = format!(
            "The call of {name} needs the consent of the user, who cannot be asked without a terminal. \
             `confirm: false` for the MCP server '{}' in the configuration allows it.",
            tool.server
        );
        eprintln!("{}", warning_text(&message));
        return Ok(json!({ "error": message }));
    } else {
        println!("{}", warning_text(&call));
        let answers = ['y', 'a', 'n'];
        match read_single_key(&answers, 'y', "[y]es, [a]lways for this tool, [n]o: ")? {
            'n' => return Ok(json!({ "error": "The user did not allow this call." })),
            'a' => {
                config
                    .read()
                    .mcp
                    .always_allowed
                    .lock()
                    .insert(name.to_string());
            }
            _ => {}
        }
    }
    let result = client
        .request(
            "tools/call",
            json!({ "name": tool.name, "arguments": arguments }),
        )
        .await?;
    let text = result_text(&result);
    if result["isError"].as_bool() == Some(true) {
        Ok(json!({ "error": text }))
    } else {
        Ok(json!({ "output": text }))
    }
}

/// Models get text. Pictures and other files are saved, so that the answer can name them.
fn result_text(result: &Value) -> String {
    let mut texts = vec![];
    for item in result["content"].as_array().into_iter().flatten() {
        let resource = &item["resource"];
        if let Some(text) = item["text"].as_str().or_else(|| resource["text"].as_str()) {
            texts.push(text.to_string());
        } else if let Some(data) = item["data"].as_str().or_else(|| resource["blob"].as_str()) {
            let mime_type = item["mimeType"]
                .as_str()
                .or_else(|| resource["mimeType"].as_str())
                .unwrap_or("application/octet-stream");
            texts.push(match save_file(data, mime_type) {
                Ok(path) => format!("[{mime_type} saved as {path}]"),
                Err(err) => format!("[{mime_type} could not be saved: {err}]"),
            });
        } else if let Some(uri) = item["uri"].as_str() {
            texts.push(format!("[{uri}]"));
        }
    }
    if texts.is_empty() && !result["structuredContent"].is_null() {
        texts.push(result["structuredContent"].to_string());
    }
    texts.join("\n")
}

fn save_file(data: &str, mime_type: &str) -> Result<String> {
    let extension = mime_type.rsplit(['/', '+']).next().unwrap_or("bin");
    let path = temp_file("-mcp-", &format!(".{}", valid_name(extension)));
    std::fs::write(&path, STANDARD.decode(data)?)?;
    Ok(path.display().to_string())
}

/// Replaces `${NAME}` with an environment variable, so that a configuration can be shared.
fn expand_variables(text: &str) -> Result<String> {
    let mut output = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("${") {
        let (name, after) = after
            .split_once('}')
            .ok_or_else(|| anyhow!("There is no '}}' after '${{' in '{text}'"))?;
        output.push_str(before);
        output
            .push_str(&std::env::var(name).map_err(|_| anyhow!("The variable {name} is not set"))?);
        rest = after;
    }
    output.push_str(rest);
    Ok(output)
}

struct McpClient {
    transport: Transport,
    next_id: AtomicI64,
    timeout: Duration,
}

enum Transport {
    Stdio(StdioTransport),
    Http(HttpTransport),
}

impl McpClient {
    async fn connect(config: &McpServerConfig) -> Result<Self> {
        let transport = match (&config.command, &config.url) {
            (Some(command), None) => Transport::Stdio(StdioTransport::start(command, config)?),
            (None, Some(url)) => Transport::Http(HttpTransport::new(url, config)?),
            _ => bail!("It needs either a `command` or a `url`"),
        };
        let client = Self {
            transport,
            next_id: AtomicI64::new(1),
            timeout: Duration::from_secs(config.timeout),
        };
        let result = client
            .request(
                "initialize",
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {},
                    "clientInfo": { "name": "termparley-ai", "version": env!("CARGO_PKG_VERSION") },
                }),
            )
            .await?;
        if let Transport::Http(http) = &client.transport {
            *http.protocol_version.lock() =
                result["protocolVersion"].as_str().map(|v| v.to_string());
        }
        client
            .send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .await?;
        Ok(client)
    }

    async fn list_tools(&self) -> Result<Vec<Value>> {
        let mut tools = vec![];
        let mut params = json!({});
        loop {
            let mut result = self.request("tools/list", params).await?;
            if let Value::Array(list) = result["tools"].take() {
                tools.extend(list);
            }
            match result["nextCursor"].as_str() {
                Some(cursor) if tools.len() < 10_000 => params = json!({ "cursor": cursor }),
                _ => return Ok(tools),
            }
        }
    }

    async fn request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        debug!("MCP request: {message}");
        let answer = async {
            match &self.transport {
                Transport::Stdio(stdio) => stdio.request(id, &message).await,
                Transport::Http(http) => http.request(id, &message).await,
            }
        };
        let answer = timeout(self.timeout, answer)
            .await
            .map_err(|_| anyhow!("There was no answer to {method} in {:?}", self.timeout))??;
        debug!("MCP response: {answer}");
        if let Some(message) = answer["error"]["message"].as_str() {
            bail!("{message}");
        }
        Ok(answer["result"].clone())
    }

    async fn send(&self, message: &Value) -> Result<()> {
        match &self.transport {
            Transport::Stdio(stdio) => stdio.send(message).await,
            Transport::Http(http) => http.post(message).await.map(|_| ()),
        }
    }
}

/// What we answer when a server asks for something
fn answer_to_server(message: &Value) -> Option<Value> {
    let id = message.get("id")?;
    let method = message["method"].as_str()?;
    Some(match method {
        "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("{method} is not supported") },
        }),
    })
}

/// Where a program listens, until it is told to end
type Stdin = Arc<tokio::sync::Mutex<Option<ChildStdin>>>;

/// Who waits for which answer. There is nothing to wait for when the program has ended.
type Waiting = Arc<Mutex<Option<HashMap<i64, oneshot::Sender<Value>>>>>;

struct StdioTransport {
    stdin: Stdin,
    waiting: Waiting,
    errors: Arc<Mutex<VecDeque<String>>>,
    /// It changes when there will be no more errors.
    errors_end: watch::Receiver<()>,
    child: tokio::sync::Mutex<Child>,
}

impl StdioTransport {
    fn start(program: &str, config: &McpServerConfig) -> Result<Self> {
        let program = expand_variables(program)?;
        // This also finds "npx.cmd" on Windows.
        let path = which::which(&program).with_context(|| format!("Cannot find '{program}'"))?;
        let mut command = Command::new(path);
        for arg in &config.args {
            command.arg(expand_variables(arg)?);
        }
        command.env_clear().envs(
            PASSED_VARIABLES
                .iter()
                .filter_map(|name| std::env::var_os(name).map(|value| (name, value))),
        );
        for (name, value) in &config.env {
            command.env(name, expand_variables(value)?);
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        // Ctrl-C stops an answer, not the servers.
        #[cfg(unix)]
        command.process_group(0);
        #[cfg(windows)]
        command.creation_flags(0x0000_0200); // CREATE_NEW_PROCESS_GROUP

        let mut child = command
            .spawn()
            .with_context(|| format!("Cannot start '{program}'"))?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            bail!("Cannot talk to '{program}'");
        };
        let stdin = Arc::new(tokio::sync::Mutex::new(Some(stdin)));
        let waiting: Waiting = Arc::new(Mutex::new(Some(HashMap::new())));
        let errors = Arc::new(Mutex::new(VecDeque::new()));

        tokio::spawn({
            let (stdin, waiting) = (stdin.clone(), waiting.clone());
            async move {
                let mut lines = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let Ok(message) = serde_json::from_str::<Value>(&line) else {
                        debug!("MCP output that is not JSON: {line}");
                        continue;
                    };
                    if let Some(answer) = answer_to_server(&message) {
                        let _ = write_line(&stdin, &answer).await;
                    } else if let Some(id) = message["id"].as_i64() {
                        let sender = waiting.lock().as_mut().and_then(|v| v.remove(&id));
                        if let Some(sender) = sender {
                            let _ = sender.send(message);
                        }
                    }
                }
                // It has ended: nobody has to wait any more.
                waiting.lock().take();
            }
        });
        let (errors_sender, errors_end) = watch::channel(());
        tokio::spawn({
            let errors = errors.clone();
            async move {
                let _errors_sender = errors_sender; // until this task has ended
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    debug!("MCP error output: {line}");
                    let mut errors = errors.lock();
                    if errors.len() == 5 {
                        errors.pop_front();
                    }
                    errors.push_back(line);
                }
            }
        });
        Ok(Self {
            stdin,
            waiting,
            errors,
            errors_end,
            child: tokio::sync::Mutex::new(child),
        })
    }

    async fn send(&self, message: &Value) -> Result<()> {
        match write_line(&self.stdin, message).await {
            Ok(()) => Ok(()),
            Err(_) => Err(self.has_ended().await),
        }
    }

    async fn request(&self, id: i64, message: &Value) -> Result<Value> {
        let (sender, receiver) = oneshot::channel();
        if let Some(waiting) = self.waiting.lock().as_mut() {
            waiting.insert(id, sender);
        } // else the sender is gone, and there is nothing to receive
        self.send(message).await?;
        match receiver.await {
            Ok(answer) => Ok(answer),
            Err(_) => Err(self.has_ended().await),
        }
    }

    /// A program has to end when its input does. It gets a moment to do so.
    async fn stop(&self) {
        self.stdin.lock().await.take();
        let mut child = self.child.lock().await;
        if timeout(Duration::from_secs(1), child.wait()).await.is_err() {
            let _ = child.start_kill();
        }
    }

    /// Why there is no answer, with the last words of the program
    async fn has_ended(&self) -> anyhow::Error {
        // Something that it has started can keep its output open.
        let mut end = self.errors_end.clone();
        let _ = timeout(Duration::from_secs(2), end.changed()).await;
        let errors: Vec<String> = self.errors.lock().iter().cloned().collect();
        if errors.is_empty() {
            anyhow!("The program has ended")
        } else {
            anyhow!("The program has ended:\n{}", errors.join("\n"))
        }
    }
}

async fn write_line(stdin: &Stdin, message: &Value) -> Result<()> {
    let mut stdin = stdin.lock().await;
    let stdin = stdin.as_mut().context("It was told to end")?;
    stdin.write_all(format!("{message}\n").as_bytes()).await?;
    stdin.flush().await?;
    Ok(())
}

struct HttpTransport {
    client: reqwest::Client,
    url: String,
    headers: Vec<(String, String)>,
    session: Mutex<Option<String>>,
    protocol_version: Mutex<Option<String>>,
}

impl HttpTransport {
    fn new(url: &str, config: &McpServerConfig) -> Result<Self> {
        let mut headers = vec![];
        for (name, value) in &config.headers {
            headers.push((name.clone(), expand_variables(value)?));
        }
        Ok(Self {
            client: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .build()?,
            url: expand_variables(url)?,
            headers,
            session: Default::default(),
            protocol_version: Default::default(),
        })
    }

    async fn post(&self, message: &Value) -> Result<reqwest::Response> {
        let mut request = self
            .client
            .post(&self.url)
            .header("Accept", "application/json, text/event-stream")
            .json(message);
        for (name, value) in &self.headers {
            request = request.header(name, value);
        }
        if let Some(session) = self.session.lock().as_ref() {
            request = request.header("Mcp-Session-Id", session);
        }
        if let Some(version) = self.protocol_version.lock().as_ref() {
            request = request.header("MCP-Protocol-Version", version);
        }
        let response = request
            .send()
            .await
            .map_err(|err| anyhow!(err.without_url()))?;
        if let Some(session) = response.headers().get("Mcp-Session-Id") {
            *self.session.lock() = session.to_str().ok().map(|v| v.to_string());
        }
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let text = response.text().await.unwrap_or_default();
        let detail = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v["error"]["message"].as_str().map(|v| v.to_string()));
        match (status.as_u16(), detail) {
            (_, Some(detail)) => bail!("{detail} ({status})"),
            (401, None) => bail!("It wants a login ({status}). Put a token into its `headers`"),
            _ => bail!("{status}"),
        }
    }

    async fn request(&self, id: i64, message: &Value) -> Result<Value> {
        let response = self.post(message).await?;
        let is_stream = response
            .headers()
            .get("Content-Type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/event-stream"));
        if !is_stream {
            return response.json().await.context("The answer is not JSON");
        }
        let mut events = EventParser::default();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            for data in events.push(&chunk?) {
                let Ok(message) = serde_json::from_str::<Value>(&data) else {
                    continue;
                };
                if let Some(answer) = answer_to_server(&message) {
                    let _ = self.post(&answer).await;
                } else if message["id"].as_i64() == Some(id) {
                    return Ok(message);
                }
            }
        }
        bail!("The server closed the connection without an answer")
    }
}

/// Collects the data of server-sent events, which can arrive in any number of pieces.
#[derive(Default)]
struct EventParser {
    buffer: Vec<u8>,
    data: Vec<String>,
}

impl EventParser {
    fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        let mut events = vec![];
        self.buffer.extend_from_slice(chunk);
        while let Some(end) = self.buffer.iter().position(|v| *v == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                if !self.data.is_empty() {
                    events.push(self.data.join("\n"));
                    self.data.clear();
                }
            } else if let Some(data) = line.strip_prefix("data:") {
                self.data
                    .push(data.strip_prefix(' ').unwrap_or(data).to_string());
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn use_tools_selects_servers() {
        let aliases = IndexMap::from([("web".to_string(), "fetch, web_search".to_string())]);
        for use_tools in ["all", "fetch", "fs, fetch", "mcp__fetch__get", "web"] {
            assert!(uses_server(use_tools, &aliases, "fetch"), "{use_tools}");
        }
        for use_tools in ["", "fetcher", "mcp__fetcher__get", "other"] {
            assert!(!uses_server(use_tools, &aliases, "fetch"), "{use_tools}");
        }
    }

    #[test]
    fn declares_tools_that_every_provider_accepts() {
        let tool = json!({
            "name": "read.file",
            "annotations": { "readOnlyHint": true },
            "inputSchema": { "$schema": "x" },
        });
        let declaration = declare_tool("my server", &tool).unwrap();
        assert_eq!(declaration.name, "mcp__my_server__read_file");
        assert_eq!(
            declaration.parameters,
            json!({ "$schema": "x", "type": "object", "properties": {} })
        );
        let mcp = declaration.mcp.unwrap();
        assert_eq!((mcp.name.as_str(), mcp.read_only), ("read.file", true));

        let long = |end: &str| {
            declare_tool("s", &json!({ "name": format!("{}{end}", "x".repeat(80)) })).unwrap()
        };
        assert_eq!(long("a").name.len(), 64);
        assert_ne!(long("a").name, long("b").name);
        assert!(!long("a").mcp.unwrap().read_only);
        assert!(declare_tool("s", &json!({})).is_none());
    }

    #[test]
    fn joins_the_content_of_a_result() {
        let result = json!({ "content": [
            { "type": "text", "text": "one" },
            { "type": "resource", "resource": { "uri": "file:///x", "text": "two" } },
            { "type": "resource_link", "uri": "file:///y" },
        ] });
        assert_eq!(result_text(&result), "one\ntwo\n[file:///y]");
        assert_eq!(
            result_text(&json!({ "structuredContent": { "a": 1 } })),
            r#"{"a":1}"#
        );

        let picture =
            json!({ "content": [{ "type": "image", "data": "aGk=", "mimeType": "image/png" }] });
        let text = result_text(&picture);
        let path = text
            .strip_prefix("[image/png saved as ")
            .unwrap()
            .strip_suffix(']')
            .unwrap();
        assert!(path.ends_with(".png"));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "hi");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn expands_variables() {
        std::env::set_var("PARLEY_TEST_TOKEN", "abc");
        assert_eq!(
            expand_variables("Bearer ${PARLEY_TEST_TOKEN}!").unwrap(),
            "Bearer abc!"
        );
        assert_eq!(expand_variables("costs $5 {}").unwrap(), "costs $5 {}");
        assert!(expand_variables("${PARLEY_TEST_MISSING}").is_err());
        assert!(expand_variables("${PARLEY_TEST_TOKEN").is_err());
    }

    #[test]
    fn parses_events_in_pieces() {
        let text =
            ": hello\r\nevent: message\r\ndata: {\"a\":\r\ndata: 1}\r\n\r\ndata:x\n\nid: 5\n\n";
        for size in [1, 3, 7, 1000] {
            let mut parser = EventParser::default();
            let events: Vec<String> = text
                .as_bytes()
                .chunks(size)
                .flat_map(|v| parser.push(v))
                .collect();
            assert_eq!(events, vec!["{\"a\":\n1}", "x"], "{size}");
        }
    }

    #[test]
    fn answers_to_servers() {
        assert_eq!(
            answer_to_server(&json!({ "id": "p", "method": "ping" })),
            Some(json!({ "jsonrpc": "2.0", "id": "p", "result": {} }))
        );
        let answer = answer_to_server(&json!({ "id": 1, "method": "roots/list" })).unwrap();
        assert_eq!(answer["error"]["code"], -32601);
        assert_eq!(
            answer_to_server(&json!({ "method": "notifications/message" })),
            None
        );
        assert_eq!(answer_to_server(&json!({ "id": 1, "result": {} })), None);
    }
}
