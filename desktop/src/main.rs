//! Desktop launcher: starts `vibe serve` and opens the local web surface.
//!
//! No webview dependency; the system browser hosts the bundled PWA. The child
//! server is stopped when the launcher exits.

use std::env;
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut port = 8787u16;
    let mut token: Option<String> = None;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => {
                port = args
                    .next()
                    .ok_or("--port requires a value")?
                    .parse()
                    .map_err(|_| "invalid port")?;
            }
            "--token" => token = Some(args.next().ok_or("--token requires a value")?),
            "--help" | "-h" => {
                println!("vibe-desktop [--port <PORT>] [--token <TOKEN>]");
                return Ok(());
            }
            other => return Err(format!("unknown argument: {other}").into()),
        }
    }

    let binary = env::var("VIBE_BIN").unwrap_or_else(|_| "vibe".to_string());
    let mut command = Command::new(&binary);
    command.args(["serve", "--port", &port.to_string()]);
    if let Some(token) = &token {
        command.args(["--token", token]);
    }
    command.stdin(Stdio::null());

    let mut child = command.spawn().map_err(|error| {
        format!("cannot start `{binary}`: {error}; set VIBE_BIN to the binary path")
    })?;

    let deadline = Instant::now() + Duration::from_secs(10);
    let address = format!("127.0.0.1:{port}");
    while Instant::now() < deadline {
        if TcpStream::connect(&address).is_ok() {
            break;
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("server exited early: {status}").into());
        }
        sleep(Duration::from_millis(200));
    }

    let url = format!("http://{address}/");
    open_browser(&url);

    let status = child.wait()?;
    println!("server stopped: {status}");
    Ok(())
}

fn open_browser(url: &str) {
    let (program, args): (&str, Vec<&str>) = if cfg!(target_os = "macos") {
        ("open", vec![url])
    } else if cfg!(target_os = "windows") {
        ("cmd", vec!["/C", "start", "", url])
    } else {
        ("xdg-open", vec![url])
    };
    let _ = Command::new(program).args(args).spawn();
}
