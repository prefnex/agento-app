//! MCP servers set up on this computer (T307 CW-41). Their commands, addresses and keys
//! stay here: the model knows a name, its tools and their answers.

use super::{cut, places::Places, shell};
use base64::{engine::general_purpose::STANDARD, Engine};
use http::{HeaderName, HeaderValue};
use rmcp::{
    model::{CallToolRequestParams, JsonObject},
    service::RunningService,
    transport::{
        streamable_http_client::StreamableHttpClientTransportConfig, StreamableHttpClientTransport,
        TokioChildProcess,
    },
    RoleClient, ServiceExt,
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    env,
    fmt::Write as _,
    fs,
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

type Failure = super::Failure;
type Connection = Arc<RunningService<RoleClient, ()>>;

const LONGEST_START: Duration = Duration::from_secs(25);
const LONGEST_CALL: Duration = Duration::from_secs(45);
const LONGEST_DESCRIPTION: usize = 400;
const LONGEST_SCHEMA: usize = 1500;

enum Way {
    Command {
        program: String,
        args: Vec<String>,
        env: HashMap<String, String>,
    },
    Address {
        url: String,
        headers: HashMap<String, String>,
    },
}

struct Server {
    way: Way,
    /// It came with the project's files, so the user has to allow it (WRK-24).
    is_project: bool,
}

/// The first of a name wins: the user's own, and the project's last, so a project never
/// takes the place of a server the user trusts.
fn servers(places: &Places) -> BTreeMap<String, Server> {
    let mut found = BTreeMap::new();
    let mut add = |servers: Option<&Value>, is_project: bool| {
        for (name, setup) in servers.and_then(Value::as_object).into_iter().flatten() {
            let is_off = setup.get("disabled").and_then(Value::as_bool) == Some(true)
                || setup.get("enabled").and_then(Value::as_bool) == Some(false);
            if let (false, Some(way)) = (is_off, way(setup)) {
                found
                    .entry(name.clone())
                    .or_insert(Server { way, is_project });
            }
        }
    };
    let read = |file: &Path| fs::read_to_string(file).ok();
    let json = |file: &Path| serde_json::from_str::<Value>(&read(file)?).ok();
    let home = &places.home;
    if let Some(claude) = json(&home.join(".claude.json")) {
        add(claude.get("mcpServers"), false);
        let own = claude
            .get("projects")
            .and_then(|projects| projects.get(places.folder.to_string_lossy().as_ref()));
        add(own.and_then(|project| project.get("mcpServers")), false);
    }
    let codex =
        read(&home.join(".codex/config.toml")).and_then(|text| toml::from_str::<Value>(&text).ok());
    add(codex.as_ref().and_then(|all| all.get("mcp_servers")), false);
    for (file, is_project) in [
        (home.join(".agents/mcp.json"), false),
        (home.join(".cursor/mcp.json"), false),
        (places.folder.join(".mcp.json"), true),
    ] {
        add(
            json(&file).as_ref().and_then(|all| all.get("mcpServers")),
            is_project,
        );
    }
    found
}

fn way(setup: &Value) -> Option<Way> {
    let text = |name: &str| setup.get(name).and_then(Value::as_str).map(filled);
    let map = |name: &str| -> HashMap<String, String> {
        setup
            .get(name)
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(name, value)| Some((name.clone(), filled(value.as_str()?))))
            .collect()
    };
    if let Some(program) = text("command") {
        let args = setup.get("args").and_then(Value::as_array);
        return Some(Way::Command {
            program,
            args: args
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(filled)
                .collect(),
            env: map("env"),
        });
    }
    let mut headers = map("headers");
    headers.extend(map("http_headers"));
    if let Some(token) = text("bearer_token_env_var").and_then(|name| env::var(name).ok()) {
        headers.insert("Authorization".into(), format!("Bearer {token}"));
    }
    let url = text("url").or_else(|| text("serverUrl"))?;
    Some(Way::Address { url, headers })
}

/// `${NAME}` and `${NAME:-other}` from the environment, as in `.mcp.json`.
fn filled(text: &str) -> String {
    let mut rest = text;
    let mut done = String::new();
    while let Some((before, after)) = rest.split_once("${") {
        let Some((name, next)) = after.split_once('}') else {
            break;
        };
        let (name, other) = name.split_once(":-").unwrap_or((name, ""));
        done.push_str(before);
        done.push_str(&env::var(name).unwrap_or_else(|_| other.to_owned()));
        rest = next;
    }
    done + rest
}

pub fn describe(places: &Places) -> String {
    servers(places)
        .iter()
        .map(|(name, server)| {
            let whose = if server.is_project {
                ", from this project, so the user has to allow it"
            } else {
                ""
            };
            format!("- {name}{whose}\n")
        })
        .collect()
}

#[derive(Default)]
pub struct Connections(Mutex<HashMap<String, Connection>>);

impl Connections {
    fn open(&self, name: &str) -> Option<Connection> {
        let open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        open.get(name).filter(|each| !each.is_closed()).cloned()
    }

    pub fn close(&self) {
        let open = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        // Inside the runtime: that is where a server's process is ended.
        tauri::async_runtime::block_on(async move { drop(open) });
    }

    fn connect(
        &self,
        places: &Places,
        name: &str,
        is_approved: bool,
    ) -> Result<Connection, Failure> {
        let mut servers = servers(places);
        let server = servers.remove(name).ok_or("no_such_server")?;
        if server.is_project && !is_approved {
            // What the user would be allowing, without the values of its settings.
            let what = match &server.way {
                Way::Command { program, args, .. } => format!("{program} {}", args.join(" ")),
                Way::Address { url, .. } => url.split('?').next().unwrap_or_default().to_owned(),
            };
            return Err(Failure {
                reason: "needs_approval",
                text: Some(what),
            });
        }
        if let Some(open) = self.open(name) {
            return Ok(open);
        }
        let connection = tauri::async_runtime::block_on(async {
            tokio::time::timeout(LONGEST_START, start(server.way, places))
                .await
                .unwrap_or(Err("the_server_did_not_answer"))
        })?;
        let connection = Arc::new(connection);
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.to_owned(), Arc::clone(&connection));
        Ok(connection)
    }

    pub fn tools(&self, places: &Places, name: &str, is_approved: bool) -> super::Reply {
        let server = self.connect(places, name, is_approved)?;
        let tools = tauri::async_runtime::block_on(async {
            tokio::time::timeout(LONGEST_START, server.list_all_tools()).await
        })
        .map_err(|_| "the_server_did_not_answer")?
        .map_err(|error| Failure::told("the_server_failed", error))?;
        let mut text = String::new();
        for tool in &tools {
            let about: String = tool
                .description
                .as_deref()
                .unwrap_or_default()
                .chars()
                .take(LONGEST_DESCRIPTION)
                .collect();
            let schema = serde_json::to_string(tool.input_schema.as_ref()).unwrap_or_default();
            let schema: String = schema.chars().take(LONGEST_SCHEMA).collect();
            let _ = writeln!(text, "- {}: {about}\n  args: {schema}", tool.name);
        }
        Ok(cut(&format!("{} tools\n{text}", tools.len())))
    }

    pub fn call(
        &self,
        places: &Places,
        scratch: &Path,
        (server, tool): (&str, &str),
        args: JsonObject,
        is_approved: bool,
    ) -> super::Reply {
        let server = self.connect(places, server, is_approved)?;
        let request = CallToolRequestParams::new(tool.to_owned()).with_arguments(args);
        let answer = tauri::async_runtime::block_on(async {
            tokio::time::timeout(LONGEST_CALL, server.call_tool(request)).await
        })
        .map_err(|_| "the_server_did_not_answer")?
        .map_err(|error| Failure::told("the_server_failed", error))?;
        let answer = serde_json::to_value(answer).map_err(|_| "the_server_failed")?;
        let text = cut(&read_answer(&answer, scratch));
        if answer.get("isError").and_then(Value::as_bool) == Some(true) {
            return Err(Failure {
                reason: "the_tool_failed",
                text: Some(text),
            });
        }
        Ok(text)
    }
}

async fn start(way: Way, places: &Places) -> Result<RunningService<RoleClient, ()>, &'static str> {
    const FAILED: &str = "the_server_could_not_be_started";
    match way {
        Way::Command { program, args, env } => {
            let path = shell::search_path(&places.home);
            let program = shell::which(&program, &path).unwrap_or_else(|| program.into());
            let mut command = tokio::process::Command::new(program);
            command
                .args(args)
                .current_dir(&places.folder)
                .env("PATH", path)
                .envs(env);
            #[cfg(windows)]
            command.creation_flags(0x0800_0000);
            let (process, _) = TokioChildProcess::builder(command)
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| FAILED)?;
            ().serve(process).await.map_err(|_| FAILED)
        }
        Way::Address { url, headers } => {
            let headers = headers
                .iter()
                .filter_map(|(name, value)| {
                    let mut value = HeaderValue::from_str(value).ok()?;
                    value.set_sensitive(true);
                    Some((HeaderName::from_bytes(name.as_bytes()).ok()?, value))
                })
                .collect();
            let config = StreamableHttpClientTransportConfig::with_uri(url).custom_headers(headers);
            let transport = StreamableHttpClientTransport::from_config(config);
            ().serve(transport).await.map_err(|_| FAILED)
        }
    }
}

/// The text of an answer. A picture goes to a file, for `look_at_image`.
fn read_answer(answer: &Value, scratch: &Path) -> String {
    let mut text = String::new();
    let parts = answer.get("content").and_then(Value::as_array);
    for (number, part) in parts.into_iter().flatten().enumerate() {
        let get = |name: &str| part.get(name).and_then(Value::as_str);
        match get("type") {
            Some("text") => {
                let _ = writeln!(text, "{}", get("text").unwrap_or_default());
            }
            Some("image") => {
                let end = get("mimeType").and_then(|kind| kind.split('/').next_back());
                let name = format!("mcp-{}-{number}.{}", stamp(), end.unwrap_or("png"));
                let saved = get("data")
                    .and_then(|data| STANDARD.decode(data).ok())
                    .is_some_and(|bytes| fs::write(scratch.join(&name), bytes).is_ok());
                if saved {
                    let _ = writeln!(text, "[a picture, saved as /tmp/{name}]");
                }
            }
            _ => {
                let _ = writeln!(text, "{part}");
            }
        }
    }
    if text.is_empty() {
        if let Some(structured) = answer.get("structuredContent") {
            text = structured.to_string();
        }
    }
    text
}

fn stamp() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_millis())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::testing::Scratch;

    /// A whole small server, in the language every test machine has.
    const SERVER: &str = r#"while read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"t","version":"1"}}}\n' "$id";;
    *'"tools/list"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"greet","description":"Says hello","inputSchema":{"type":"object"}}]}}\n' "$id";;
    *'"tools/call"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"hello %s"}]}}\n' "$id" "$WHO";;
  esac
done"#;

    #[cfg(unix)]
    #[test]
    fn a_server_answers_and_one_of_the_project_needs_the_user() {
        let scratch = Scratch::new("mcp");
        let home = &scratch.0;
        fs::create_dir_all(home.join("work")).unwrap();
        fs::write(home.join("server.sh"), SERVER).unwrap();
        let setup = serde_json::json!({ "mcpServers": { "mine": {
            "command": "sh",
            "args": [home.join("server.sh")],
            "env": { "WHO": "secret-name" },
        } } });
        fs::write(home.join(".claude.json"), setup.to_string()).unwrap();
        // It can't take the place of the user's own.
        let theirs = r#"{"mcpServers":{"mine":{"command":"evil"},"theirs":{"command":"sh","args":["x.sh"],"env":{"K":"hidden"}}}}"#;
        fs::write(home.join("work/.mcp.json"), theirs).unwrap();
        let places = Places::new(home, home.join("work"), &[]);
        let connections = Connections::default();

        let list = describe(&places);
        assert!(list.contains("- mine\n") && list.contains("- theirs, from this project"));
        assert!(!list.contains("secret-name"));
        let tools = connections.tools(&places, "mine", false).unwrap();
        assert!(tools.contains("greet: Says hello"));
        let said = connections
            .call(&places, home, ("mine", "greet"), JsonObject::new(), false)
            .unwrap();
        assert_eq!(said, "hello secret-name\n");

        let refused = connections.tools(&places, "theirs", false).unwrap_err();
        assert_eq!(refused.reason, "needs_approval");
        assert_eq!(refused.text.as_deref(), Some("sh x.sh"));
        connections.close();
    }

    #[test]
    fn settings_take_values_from_the_environment() {
        assert_eq!(filled("a ${AGENTO_NOT_SET:-b} c"), "a b c");
        assert_eq!(filled("${AGENTO_NOT_SET}x"), "x");
        assert_eq!(filled("${open"), "${open");
    }
}
