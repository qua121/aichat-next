//! Runs the program with a model and with MCP servers that are not real.

use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::{Arc, Mutex},
};

// --- an MCP server ---------------------------------------------------------

fn answer(message: &Value) -> Option<Value> {
    let id = message.get("id")?;
    let params = &message["params"];
    let result = match message["method"].as_str()? {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"],
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "fake", "version": "1" },
        }),
        // in two pages
        "tools/list" if params["cursor"].is_null() => json!({
            "tools": [{
                "name": "read_file",
                "description": "Reads a file",
                "inputSchema": { "type": "object", "properties": { "path": { "type": "string" } } },
                "annotations": { "readOnlyHint": true },
            }],
            "nextCursor": "2",
        }),
        "tools/list" => json!({ "tools": [
            { "name": "delete_file", "inputSchema": { "type": "object" } },
            { "name": "fail", "inputSchema": { "type": "object" } },
        ] }),
        "tools/call" => {
            let text = format!("{} {}", params["name"].as_str()?, params["arguments"]);
            json!({ "content": [{ "type": "text", "text": text }], "isError": params["name"] == "fail" })
        }
        _ => {
            return Some(
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "unknown" } }),
            )
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// Not a test: the tests start this program again with this name.
#[test]
#[ignore]
fn server_on_standard_input() {
    if std::env::var("OPENAI_API_KEY").is_ok() {
        eprintln!("The server can see the API keys");
        std::process::exit(1);
    }
    println!("this is not JSON");
    println!(
        "{}",
        json!({ "jsonrpc": "2.0", "id": "a", "method": "ping" })
    );
    for line in std::io::stdin().lines() {
        let message: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if let Some(answer) = answer(&message) {
            println!("{answer}");
        }
    }
}

fn stdio_server() -> Value {
    json!({
        "command": std::env::current_exe().unwrap(),
        "args": ["--exact", "server_on_standard_input", "--ignored", "--nocapture"],
    })
}

// --- a model, and an MCP server with an address ----------------------------

struct Server {
    address: String,
    requests: Arc<Mutex<Vec<(String, String, Value)>>>, // path, head, body
}

impl Server {
    /// The model wants to use `tool` once, and then repeats what the tool has said.
    fn start(tool: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(vec![]));
        std::thread::spawn({
            let requests = requests.clone();
            move || {
                for stream in listener.incoming() {
                    let requests = requests.clone();
                    std::thread::spawn(move || serve(stream.unwrap(), tool, &requests));
                }
            }
        });
        Self { address, requests }
    }

    fn bodies(&self, path: &str) -> Vec<Value> {
        let requests = self.requests.lock().unwrap();
        requests
            .iter()
            .filter(|v| v.0 == path)
            .map(|v| v.2.clone())
            .collect()
    }
}

fn serve(mut stream: TcpStream, tool: &str, requests: &Mutex<Vec<(String, String, Value)>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        if reader.read_line(&mut head).unwrap_or(0) == 0 {
            return;
        }
    }
    let length = head
        .lines()
        .find_map(|v| {
            v.to_lowercase()
                .strip_prefix("content-length: ")
                .map(|v| v.parse().unwrap())
        })
        .unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let path = head.split(' ').nth(1).unwrap().to_string();
    requests
        .lock()
        .unwrap()
        .push((path.clone(), head, body.clone()));

    let (kind, headers, body) = if path == "/mcp" {
        match answer(&body) {
            // The answer comes after another message, in the middle of a stream.
            Some(answer) => (
                "text/event-stream",
                "Mcp-Session-Id: s1\r\n",
                format!(
                    "event: message\ndata: {}\n\ndata: {answer}\n\n",
                    json!({ "method": "notifications/message" })
                ),
            ),
            None => ("application/json", "", String::new()),
        }
    } else {
        let messages = body["messages"].as_array().unwrap();
        let last = messages.last().unwrap();
        let message = if last["role"] == "tool" {
            json!({ "role": "assistant", "content": format!("It said: {}", last["content"].as_str().unwrap()) })
        } else {
            let function = json!({ "name": tool, "arguments": "{\"path\":\"/x\"}" });
            json!({ "role": "assistant", "content": null, "tool_calls": [{ "index": 0, "id": "c1", "type": "function", "function": function }] })
        };
        if body["stream"] == true {
            let chunk = json!({ "choices": [{ "index": 0, "delta": message }] });
            (
                "text/event-stream",
                "",
                format!("data: {chunk}\n\ndata: [DONE]\n\n"),
            )
        } else {
            (
                "application/json",
                "",
                json!({ "id": "1", "choices": [{ "index": 0, "message": message }] }).to_string(),
            )
        }
    };
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

// --- the program -----------------------------------------------------------

struct Directory(PathBuf);

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(name: &str, model: &Server, settings: Value) -> Output {
    let directory =
        Directory(std::env::temp_dir().join(format!("parley-test-{}-{name}", std::process::id())));
    std::fs::create_dir_all(&directory.0).unwrap();
    let mut config = json!({
        "model": "fake:model",
        "stream": false,
        "save": false,
        "clients": [{
            "type": "openai-compatible",
            "name": "fake",
            "api_base": format!("{}/v1", model.address),
            "api_key": "x",
            "models": [{ "name": "model", "supports_function_calling": true }],
        }],
    });
    for (key, value) in settings.as_object().unwrap() {
        config[key] = value.clone();
    }
    std::fs::write(directory.0.join("config.yaml"), config.to_string()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_parley"))
        .arg("hello")
        .env("PARLEY_CONFIG_DIR", &directory.0)
        .env("OPENAI_API_KEY", "secret")
        .env("NO_PROXY", "127.0.0.1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    output
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn tool_names(request: &Value) -> Vec<&str> {
    let tools = request["tools"].as_array().unwrap();
    tools
        .iter()
        .map(|v| v["function"]["name"].as_str().unwrap())
        .collect()
}

#[test]
fn uses_a_tool_of_a_program() {
    for stream in [false, true] {
        let model = Server::start("mcp__files__read_file");
        let settings = json!({ "stream": stream, "use_tools": "files", "mcp_servers": { "files": stdio_server() } });
        let output = run(&format!("program-{stream}"), &model, settings);
        assert_eq!(stderr(&output), "");
        assert!(
            stdout(&output).contains(r#"read_file {\"path\":\"/x\"}"#),
            "{}",
            stdout(&output)
        );

        let requests = model.bodies("/v1/chat/completions");
        assert_eq!(requests.len(), 2);
        assert_eq!(
            tool_names(&requests[0]),
            [
                "mcp__files__read_file",
                "mcp__files__delete_file",
                "mcp__files__fail"
            ]
        );
        assert_eq!(
            requests[0]["tools"][0]["function"]["parameters"]["properties"]["path"]["type"],
            "string"
        );
        assert_eq!(
            requests[0]["tools"][1]["function"]["parameters"]["properties"],
            json!({})
        );
    }
}

#[test]
fn uses_a_tool_of_an_address() {
    let model = Server::start("mcp__web__read_file");
    let server = json!({ "url": format!("{}/mcp", model.address), "headers": { "Authorization": "Bearer ${HOME_OF_TEST}" } });
    std::env::set_var("HOME_OF_TEST", "token");
    let output = run(
        "address",
        &model,
        json!({ "use_tools": "mcp__web__read_file", "mcp_servers": { "web": server } }),
    );
    assert_eq!(stderr(&output), "");
    assert!(stdout(&output).contains("It said: "), "{}", stdout(&output));
    // only the one that is in use
    assert_eq!(
        tool_names(&model.bodies("/v1/chat/completions")[0]),
        ["mcp__web__read_file"]
    );

    let requests = model.requests.lock().unwrap();
    let heads: Vec<String> = requests
        .iter()
        .filter(|v| v.0 == "/mcp")
        .map(|v| v.1.to_lowercase())
        .collect();
    assert_eq!(heads.len(), 5); // initialize, initialized, two pages of tools, the call
    assert!(heads
        .iter()
        .all(|v| v.contains("authorization: bearer token")));
    assert!(!heads[0].contains("mcp-session-id"));
    assert!(heads[1..]
        .iter()
        .all(|v| v.contains("mcp-session-id: s1") && v.contains("mcp-protocol-version: ")));
}

#[test]
fn asks_before_a_tool_changes_something() {
    let settings = |confirm: Value| {
        let mut server = stdio_server();
        server["confirm"] = confirm;
        json!({ "use_tools": "files", "mcp_servers": { "files": server } })
    };
    // Nobody is there to be asked.
    let model = Server::start("mcp__files__delete_file");
    let output = run("ask", &model, settings(Value::Null));
    assert!(
        stderr(&output).contains("needs the consent of the user"),
        "{}",
        stderr(&output)
    );
    assert!(
        !stdout(&output).contains("delete_file {"),
        "{}",
        stdout(&output)
    );

    let model = Server::start("mcp__files__delete_file");
    let output = run("allowed", &model, settings(json!(false)));
    assert_eq!(stderr(&output), "");
    assert!(
        stdout(&output).contains("delete_file {"),
        "{}",
        stdout(&output)
    );

    // Also reading, if the user wants that.
    let model = Server::start("mcp__files__read_file");
    let output = run("always", &model, settings(json!(true)));
    assert!(
        stderr(&output).contains("needs the consent of the user"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn errors_of_a_tool_go_to_the_model() {
    let model = Server::start("mcp__files__fail");
    let mut server = stdio_server();
    server["confirm"] = json!(false);
    let output = run(
        "fail",
        &model,
        json!({ "use_tools": "files", "mcp_servers": { "files": server } }),
    );
    assert!(
        stdout(&output).contains(r#"It said: {"error":"fail "#),
        "{}",
        stdout(&output)
    );
}

#[test]
fn servers_that_are_not_used_do_not_start() {
    let model = Server::start("nothing");
    let broken = json!({ "command": "there-is-no-such-program" });
    for (name, use_tools) in [("none", Value::Null), ("other", json!("other"))] {
        let settings = json!({ "use_tools": use_tools, "mcp_servers": { "broken": broken } });
        let directory = format!("unused-{name}");
        // The model asks for a tool that does not exist, which ends the program.
        let output = std::panic::catch_unwind(|| run(&directory, &model, settings.clone()));
        assert!(output.is_err());
        assert!(model
            .bodies("/v1/chat/completions")
            .iter()
            .all(|v| v["tools"].is_null()));
    }
}

#[test]
fn a_server_that_fails_is_left_out() {
    let model = Server::start("mcp__files__read_file");
    let broken =
        json!({ "command": std::env::current_exe().unwrap(), "args": ["--no-such-option"] });
    let settings =
        json!({ "use_tools": "all", "mcp_servers": { "broken": broken, "files": stdio_server() } });
    let output = run("broken", &model, settings);
    assert!(
        stderr(&output).contains("The MCP server 'broken' is not available: The program has ended"),
        "{}",
        stderr(&output)
    );
    assert!(
        stderr(&output).contains("no-such-option"),
        "the reason is missing: {}",
        stderr(&output)
    );
    assert!(stdout(&output).contains("It said: "));
}

#[test]
fn settings_of_aichat_are_used() {
    let directory = Directory(
        std::env::temp_dir().join(format!("parley-test-{}-settings", std::process::id())),
    );
    let of_aichat = directory.0.join("aichat");
    std::fs::create_dir_all(of_aichat.join("roles")).unwrap();
    std::fs::write(of_aichat.join("roles/old.md"), "Be brief").unwrap();
    std::fs::write(of_aichat.join("config.yaml"), "clients: []\n").unwrap();
    let has_old_role = |variables: &[(&str, &str)]| {
        let output = Command::new(env!("CARGO_BIN_EXE_parley"))
            .arg("--list-roles")
            .env_remove("PARLEY_CONFIG_DIR")
            .env_remove("AICHAT_CONFIG_DIR")
            .env("XDG_CONFIG_HOME", &directory.0)
            .envs(variables.iter().copied())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", stderr(&output));
        stdout(&output).lines().any(|v| v == "old")
    };
    assert!(has_old_role(&[]), "the directory of aichat");
    let other = directory.0.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("config.yaml"), "clients: []\n").unwrap();
    let other = other.to_str().unwrap();
    assert!(
        !has_old_role(&[("AICHAT_CONFIG_DIR", other)]),
        "AICHAT_CONFIG_DIR"
    );
    let ours = ("PARLEY_CONFIG_DIR", of_aichat.to_str().unwrap());
    assert!(
        has_old_role(&[("AICHAT_CONFIG_DIR", other), ours]),
        "PARLEY_CONFIG_DIR wins"
    );
    std::fs::create_dir_all(directory.0.join("parley")).unwrap();
    std::fs::write(directory.0.join("parley/config.yaml"), "clients: []\n").unwrap();
    assert!(!has_old_role(&[]), "a directory of its own wins");
}
