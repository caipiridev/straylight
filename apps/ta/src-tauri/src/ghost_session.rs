//! One long-lived Ghost Protocol process shared by every call. Starting the CLI for each call takes
//! over a second. This process answers calls side by side, so Stop does not queue behind scans.
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

const START_TIMEOUT: Duration = Duration::from_secs(10);
/// The game can take about 20 seconds to answer when it starts a cast.
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);

/// Callers waiting for a reply, by request ID. None once the process has closed its output.
type Waiting = Arc<Mutex<Option<HashMap<u64, mpsc::Sender<Value>>>>>;

#[derive(Debug, PartialEq)]
pub enum Lost {
    /// The process never received the request, so it is safe to send again.
    Unsent,
    /// The request was sent and may have taken effect. Never repeat it automatically.
    Unanswered,
}

pub struct Session {
    child: Mutex<Child>,
    input: Mutex<ChildStdin>,
    waiting: Waiting,
    next: AtomicU64,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

impl Session {
    pub fn start(mut command: Command) -> Option<Self> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let input = child.stdin.take()?;
        let output = child.stdout.take()?;
        let waiting: Waiting = Arc::new(Mutex::new(Some(HashMap::new())));
        let replies = Arc::clone(&waiting);
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                let Ok(message) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                // Skip notifications and requests from the server.
                if message.get("method").is_some() {
                    continue;
                }
                if let Some(id) = message["id"].as_u64()
                    && let Some(caller) = lock(&replies).as_mut().and_then(|all| all.remove(&id))
                {
                    let _ = caller.send(message);
                }
            }
            // Dropping the senders wakes everyone still waiting.
            *lock(&replies) = None;
        });
        let session = Self {
            child: Mutex::new(child),
            input: Mutex::new(input),
            waiting,
            next: AtomicU64::new(1),
        };
        let greeting = session
            .send(
                "initialize",
                json!({
                    "protocolVersion": "2025-06-18", "capabilities": {},
                    "clientInfo": {"name": "continuity", "version": env!("CARGO_PKG_VERSION")}
                }),
                START_TIMEOUT,
            )
            .ok()?;
        greeting.get("result")?;
        session
            .write(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
            .ok()?;
        Some(session)
    }

    /// Runs a game command and returns the server's reply message.
    pub fn call(&self, name: &str, arguments: &Value) -> Result<Value, Lost> {
        self.send(
            "tools/call",
            json!({"name": "call_command", "arguments": {"name": name, "params": arguments}}),
            REPLY_TIMEOUT,
        )
    }

    pub fn open(&self) -> bool {
        lock(&self.waiting).is_some()
    }

    fn write(&self, message: &Value) -> std::io::Result<()> {
        let mut input = lock(&self.input);
        input.write_all(format!("{message}\n").as_bytes())?;
        input.flush()
    }

    fn send(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, Lost> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (caller, reply) = mpsc::channel();
        lock(&self.waiting)
            .as_mut()
            .ok_or(Lost::Unsent)?
            .insert(id, caller);
        let message = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let result = if self.write(&message).is_err() {
            Err(Lost::Unsent)
        } else {
            reply.recv_timeout(timeout).map_err(|_| Lost::Unanswered)
        };
        if result.is_err()
            && let Some(waiting) = lock(&self.waiting).as_mut()
        {
            waiting.remove(&id);
        }
        result
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let mut child = lock(&self.child);
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Holds the reply to "slow" until "fast" has been answered, and exits on "die".
    const SERVER: &str = r#"
        reply() { printf '{"jsonrpc":"2.0","id":%s,"result":{"for":"%s"}}\n' "$1" "$2"; }
        while read -r line; do
            id=${line#*\"id\":}; id=${id%%,*}
            case $line in
                *initialize\"*) reply "$id" start ;;
                *slow*) held=$id ;;
                *fast*) echo noise; reply "$id" fast; reply "$held" slow ;;
                *die*) exit 0 ;;
            esac
        done"#;

    fn session() -> Session {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", SERVER]);
        Session::start(command).unwrap()
    }

    #[test]
    fn a_waiting_call_does_not_hold_up_another() {
        let session = session();
        thread::scope(|scope| {
            let slow = scope.spawn(|| session.call("slow", &json!({})));
            while lock(&session.waiting).as_ref().unwrap().is_empty() {
                thread::yield_now();
            }
            thread::sleep(Duration::from_millis(100));
            let fast = session.call("fast", &json!({})).unwrap();
            assert_eq!(fast["result"]["for"], "fast");
            assert_eq!(slow.join().unwrap().unwrap()["result"]["for"], "slow");
        });
    }

    #[test]
    fn a_lost_reply_is_distinct_from_an_unsent_request() {
        let session = session();
        assert_eq!(session.call("die", &json!({})), Err(Lost::Unanswered));
        assert!(!session.open());
        assert_eq!(session.call("fast", &json!({})), Err(Lost::Unsent));
    }

    #[test]
    fn a_process_that_cannot_serve_gives_no_session() {
        assert!(Session::start(Command::new("/usr/bin/true")).is_none());
    }
}
