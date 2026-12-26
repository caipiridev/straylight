use crate::ghost_session::{Lost, Session};
use crate::pilot;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    env,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::Duration,
};

const PROGRAM: &str = "Straylight";
const LAUNCHER: &str = "com.ccpgames.eve-frontier-launcher";
const SCOPES: &str = "observe,nav,ship,cargo,industry";

struct GhostError {
    code: String,
    message: String,
}

impl From<String> for GhostError {
    fn from(message: String) -> Self {
        Self {
            code: String::new(),
            message,
        }
    }
}

fn executable() -> Result<PathBuf, String> {
    if !cfg!(target_os = "macos") {
        return Err("This Straylight build supports the macOS Stillness client.".to_owned());
    }
    let home = env::var_os("HOME").ok_or("Could not locate your home folder.")?;
    let path = PathBuf::from(home).join(
        "Library/Application Support/EVE Frontier/SharedCache/stillness/EVE.app/Contents/Resources/build/bin64/ghostprotocol",
    );
    if !path.is_file() {
        return Err("Ghost Protocol was not found in the macOS Stillness installation.".to_owned());
    }
    Ok(path)
}

fn client(path: &PathBuf) -> Command {
    let mut command = Command::new(path);
    if let Some(character) = pilot::character() {
        command.args(["--character", character]);
    }
    command.args(["--program", PROGRAM]);
    command
}

fn failure(output: &Output) -> GhostError {
    refusal(&String::from_utf8_lossy(&output.stderr))
}

fn refusal(error: &str) -> GhostError {
    let response: Value = serde_json::from_str(error.trim()).unwrap_or_default();
    let code = response["data"]["code"]
        .as_str()
        .or_else(|| response["code"].as_str())
        .unwrap_or("");
    let message = response["message"]
        .as_str()
        .or_else(|| {
            let detail = error.trim();
            (!detail.is_empty()).then_some(detail)
        })
        .unwrap_or(
            "Ghost Protocol did not respond. Check external program access in EVE Frontier.",
        );
    GhostError {
        code: code.to_owned(),
        message: message.to_owned(),
    }
}

static SESSION: Mutex<Option<Arc<Session>>> = Mutex::new(None);

fn current() -> MutexGuard<'static, Option<Arc<Session>>> {
    SESSION.lock().unwrap_or_else(|error| error.into_inner())
}

fn session() -> Option<Arc<Session>> {
    let mut slot = current();
    if slot.as_ref().is_none_or(|session| !session.open()) {
        let mut command = client(&executable().ok()?);
        command.args(["mcp", "--meta"]);
        *slot = Session::start(command).map(Arc::new);
    }
    slot.clone()
}

/// Makes later calls start a new process. Calls already in progress keep the old one.
fn retire(session: &Arc<Session>) {
    let mut slot = current();
    if slot.as_ref().is_some_and(|open| Arc::ptr_eq(open, session)) {
        *slot = None;
    }
}

fn read_reply(reply: &Value) -> Result<Value, GhostError> {
    if let Some(message) = reply["error"]["message"].as_str() {
        return Err(message.to_owned().into());
    }
    let text = reply["result"]["content"][0]["text"].as_str().unwrap_or("");
    if reply["result"]["isError"] == true {
        return Err(refusal(text));
    }
    serde_json::from_str(text).map_err(|_| {
        "Ghost Protocol returned an unreadable response."
            .to_owned()
            .into()
    })
}

fn request(name: &str, arguments: Value) -> Result<Value, GhostError> {
    for _ in 0..2 {
        let Some(session) = session() else { break };
        match session.call(name, &arguments) {
            Ok(reply) => return read_reply(&reply),
            Err(Lost::Unsent) => retire(&session),
            Err(Lost::Unanswered) => {
                retire(&session);
                return Err(format!(
                    "Ghost Protocol did not answer {name}. It may still have taken effect, so check the game."
                )
                .into());
            }
        }
    }
    // The one-shot CLI also explains why a session could not start, such as a missing pairing.
    request_once(name, arguments)
}

fn request_once(name: &str, arguments: Value) -> Result<Value, GhostError> {
    let request = json!({"command": name, "arguments": arguments}).to_string();
    let mut child = client(&executable()?)
        .arg("call-json")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not launch Ghost Protocol: {error}"))?;
    let sent = child
        .stdin
        .take()
        .ok_or("Could not open the Ghost Protocol command stream.")
        .and_then(|mut input| {
            input
                .write_all(request.as_bytes())
                .map_err(|_| "Could not send the Ghost Protocol command.")
        });
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(failure(&output));
    }
    sent.map_err(str::to_owned)?;
    serde_json::from_slice(&output.stdout).map_err(|_| {
        "Ghost Protocol returned an unreadable response."
            .to_owned()
            .into()
    })
}

/// How long to wait when the game refused a command only because it came too soon.
fn too_soon(message: &str) -> Option<Duration> {
    let (_, left) = message.split_once("ThrottleGeneric: remainingTime ")?;
    let digits = left.split(|c: char| !c.is_ascii_digit()).next()?;
    // The game counts in units of 100 nanoseconds.
    let left = Duration::from_micros(digits.parse::<u64>().ok()? / 10);
    (left <= Duration::from_secs(2)).then_some(left + Duration::from_millis(50))
}

pub fn call(name: &str, arguments: Value) -> Result<Value, String> {
    for _ in 0..3 {
        match request(name, arguments.clone()) {
            // A refused command had no effect, so sending it again is safe.
            Err(error) if let Some(wait) = too_soon(&error.message) => thread::sleep(wait),
            reply => return reply.map_err(|error| error.message),
        }
    }
    request(name, arguments).map_err(|error| error.message)
}

#[derive(Serialize)]
pub struct Setup {
    state: &'static str,
    character: Option<&'static str>,
    detail: String,
}

impl Setup {
    fn new(state: &'static str, detail: impl Into<String>) -> Self {
        Self {
            state,
            character: pilot::character(),
            detail: detail.into(),
        }
    }
}

fn check_setup() -> Setup {
    let path = match executable() {
        Ok(path) => path,
        Err(message) => return Setup::new("missing", message),
    };
    match request("get_ship_state", json!({})) {
        Ok(_) => Setup::new("ready", ""),
        Err(error) => {
            let state = match error.code.as_str() {
                "not_paired" => "pair",
                "no_character" => "login",
                "no_client" => {
                    let running: Option<Vec<Value>> = Command::new(path)
                        .arg("list")
                        .output()
                        .ok()
                        .filter(|output| output.status.success())
                        .and_then(|output| serde_json::from_slice(&output.stdout).ok());
                    match running {
                        Some(clients)
                            if clients.iter().any(|entry| {
                                entry["character_name"].as_str().is_some_and(|name| {
                                    pilot::character()
                                        .is_none_or(|wanted| name.eq_ignore_ascii_case(wanted))
                                })
                            }) =>
                        {
                            "access"
                        }
                        Some(clients) if !clients.is_empty() => "login",
                        _ => "offline",
                    }
                }
                "pipe_error" | "scope_denied" => "access",
                "protocol_mismatch" => "update",
                _ => "error",
            };
            Setup::new(state, error.message)
        }
    }
}

#[tauri::command]
pub async fn ghost_protocol_setup() -> Result<Setup, String> {
    tauri::async_runtime::spawn_blocking(check_setup)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn open_eve_frontier() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(|| {
        if !cfg!(target_os = "macos") {
            return Err("Open the EVE Frontier launcher on this platform.".to_owned());
        }
        let output = Command::new("/usr/bin/open").args(["-b", LAUNCHER]).output()
            .map_err(|error| format!("Could not open the EVE Frontier launcher: {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err("The EVE Frontier launcher could not be opened. Check that it is installed in Applications.".to_owned())
        }
    }).await.map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn pair_ghost_protocol() -> Result<(), String> {
    static PAIRING: Mutex<()> = Mutex::new(());
    tauri::async_runtime::spawn_blocking(|| {
        let _pairing = PAIRING
            .try_lock()
            .map_err(|_| "A Ghost Protocol pairing request is already in progress.".to_owned())?;
        let setup = check_setup();
        match setup.state {
            "ready" => return Ok(()),
            "pair" => {}
            _ => return Err(setup.detail),
        }
        let output = client(&executable()?)
            .args(["pair", "--scopes", SCOPES])
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("Could not request Ghost Protocol pairing: {error}"))?;
        if output.status.success() {
            // Start afresh with the new pairing.
            *current() = None;
            Ok(())
        } else {
            Err(failure(&output).message)
        }
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_brief_throttle_is_waited_out() {
        // Captured from the live game.
        let refused = "The game refused it (ThrottleGeneric: remainingTime 3093615); the same call fails again until the situation changes";
        assert_eq!(too_soon(refused), Some(Duration::from_micros(359_361)));
        assert_eq!(too_soon("The game refused it (CastCommitted)"), None);
        assert_eq!(
            too_soon("ThrottleGeneric: remainingTime 600000000"),
            None,
            "A minute is too long to hold up a command."
        );
    }

    #[test]
    fn replies_keep_the_games_answer_and_error_code() {
        let reply = |text: &str, failed: bool| json!({"id": 1, "result": {"content": [{"type": "text", "text": text}], "isError": failed}});
        let answer = read_reply(&reply(r#"{"speed":0.0}"#, false));
        assert_eq!(answer.ok(), Some(json!({"speed": 0.0})));
        // Captured from the live server.
        let error = read_reply(&reply(
            r#"{"code":-32000,"data":{"code":"game_error"},"message":"No object 1 near your ship"}"#,
            true,
        ))
        .err()
        .unwrap();
        assert_eq!(
            (error.code.as_str(), error.message.as_str()),
            ("game_error", "No object 1 near your ship")
        );
        assert!(read_reply(&reply("not JSON", false)).is_err());
    }

    /// Read-only check against the running game: `cargo test live_ -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs the game client"]
    fn live_calls_are_fast_and_match_the_cli() {
        let ship = |value: Result<Value, GhostError>| {
            value.map_err(|error| error.message).unwrap()["ship_item_id"].clone()
        };
        assert_eq!(
            ship(request("get_ship_state", json!({}))),
            ship(request_once("get_ship_state", json!({})))
        );
        let missing = json!({"ball_id": "1"});
        let codes = [
            request("get_direction", missing.clone()),
            request_once("get_direction", missing),
        ]
        .map(|reply| reply.err().unwrap().code);
        assert_eq!(codes[0], codes[1]);
        let start = std::time::Instant::now();
        for _ in 0..10 {
            ship(request("get_ship_state", json!({})));
        }
        let each = start.elapsed() / 10;
        println!("Average call: {each:?}");
        assert!(each.as_millis() < 700);
    }
}
