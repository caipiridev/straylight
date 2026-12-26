//! Serve a public-only browser build on demand. No filesystem reads, API or keys.
//! The fragment identifies the selected object and never goes to this server.
use std::{
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    thread,
    time::{Duration, Instant},
};

fn asset(path: &str) -> Option<(&'static str, &'static [u8])> {
    match path {
        "/" => Some((
            "text/html; charset=utf-8",
            include_bytes!("../../wallet-dist/index.html"),
        )),
        "/app.js" => Some((
            "text/javascript; charset=utf-8",
            include_bytes!("../../wallet-dist/app.js"),
        )),
        "/style.css" => Some(("text/css", include_bytes!("../../wallet-dist/style.css"))),
        "/rusty-thruster.png" | "/visitor/rusty-thruster.png" => Some((
            "image/png",
            include_bytes!("../../wallet-dist/rusty-thruster.png"),
        )),
        "/visitor/" => Some((
            "text/html; charset=utf-8",
            include_bytes!("../../visitor/dist/index.html"),
        )),
        "/visitor/app.js" => Some((
            "text/javascript; charset=utf-8",
            include_bytes!("../../visitor/dist/app.js"),
        )),
        "/visitor/style.css" => Some(("text/css", include_bytes!("../../visitor/dist/style.css"))),
        "/visitor/Oxanium-OFL.txt" => Some((
            "text/plain; charset=utf-8",
            include_bytes!("../../visitor/dist/Oxanium-OFL.txt"),
        )),
        _ => None,
    }
}
fn respond(mut stream: TcpStream, host: &str) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut buf = [0; 8192];
    let mut len = 0;
    while len < buf.len() {
        let n = stream.read(&mut buf[len..])?;
        if n == 0 {
            return Ok(());
        }
        len += n;
        if buf[..len].windows(4).any(|p| p == b"\r\n\r\n") {
            break;
        }
    }
    let request = String::from_utf8_lossy(&buf[..len]);
    let mut lines = request.lines();
    let path = lines
        .next()
        .and_then(|line| line.strip_prefix("GET "))
        .and_then(|s| s.split_once(' '))
        .map(|(p, _)| p);
    let local = lines.any(|l| {
        l.split_once(':')
            .is_some_and(|(k, v)| k.eq_ignore_ascii_case("host") && v.trim() == host)
    });
    if let Some((mime, data)) = path.filter(|_| local).and_then(asset) {
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
            data.len()
        )?;
        stream.write_all(data)
    } else {
        stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
    }
}
fn valid(id: &str) -> bool {
    id.len() == 66 && id.starts_with("0x") && id[2..].bytes().all(|b| b.is_ascii_hexdigit())
}
fn valid_power(power: &str) -> bool {
    power.split(',').all(|entry| {
        entry.split_once('=').is_some_and(|(key, state)| {
            !key.is_empty()
                && key.bytes().all(|b| b.is_ascii_digit())
                && key.parse::<u64>().is_ok()
                && matches!(state, "0" | "1")
        })
    })
}

pub fn launch(entity: &str, tab: u8, power: Option<&str>) -> io::Result<()> {
    if !entity.is_empty() && !valid(entity) {
        return Err(io::Error::other("Invalid Sui ID"));
    }
    if power.is_some_and(|draft| tab != 1 || entity.is_empty() || !valid_power(draft)) {
        return Err(io::Error::other("Invalid Engineering draft"));
    }
    let mut path = format!("/#{entity}:{tab}");
    if let Some(draft) = power {
        path.push(':');
        path.push_str(draft);
    }
    open(&path)
}

pub fn launch_visitor() -> io::Result<()> {
    open("/visitor/")
}

fn open(path: &str) -> io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let host = listener.local_addr()?.to_string();
    let url = format!("http://{host}{path}");
    #[cfg(target_os = "macos")]
    let status = Command::new("open")
        .args(["-a", "Brave Browser", &url])
        .status()?;
    #[cfg(target_os = "windows")]
    let status = Command::new("explorer.exe").arg(&url).status()?;
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let status = Command::new("xdg-open").arg(&url).status()?;
    if !status.success() {
        return Err(io::Error::other("Could not open browser"));
    }
    thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(120);
        while Instant::now() < deadline {
            match listener.accept() {
                Ok((stream, _)) => {
                    let _ = respond(stream, &host);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(50))
                }
                Err(_) => break,
            }
        }
    });
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limited_assets() {
        for path in [
            "/",
            "/visitor/",
            "/visitor/app.js",
            "/visitor/style.css",
            "/visitor/rusty-thruster.png",
            "/visitor/Oxanium-OFL.txt",
        ] {
            assert!(asset(path).is_some());
        }
        for path in [
            "/../snapshot.json",
            "/visitor/snapshot.json",
            "/visitor/../snapshot.json",
        ] {
            assert!(asset(path).is_none());
        }
    }
    #[test]
    fn power_draft_validation() {
        assert!(valid_power("12=0,18446744073709551615=1"));
        for invalid in [
            "",
            "12=2",
            "18446744073709551616=1",
            "+12=1",
            "12=0&other=1",
        ] {
            assert!(!valid_power(invalid));
        }
    }

    #[test]
    fn id_validation() {
        assert!(valid(&format!("0x{}", "1".repeat(64))));
        assert!(!valid("0x12#abc"));
    }
}
