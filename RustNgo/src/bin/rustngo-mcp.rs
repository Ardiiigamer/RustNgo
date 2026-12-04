//! Pont entre l'appli Claude (MCP sur stdio) et le navigateur RustNgo (canal nommé local).
//! À déclarer dans la configuration de Claude : {"mcpServers": {"rustngo": {"command": "...\\rustngo-mcp.exe"}}}

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};

fn token_path() -> Option<std::path::PathBuf> {
    std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join("RustNgo").join("claude-token.txt"))
}

const NOT_RUNNING: &str = "RustNgo n'est pas ouvert, ou l'accès Claude n'y est pas activé (bouton Claude de la barre d'outils).";

fn call_browser(tool: &str, args: &Value) -> Result<String, String> {
    let token = token_path().and_then(|p| std::fs::read_to_string(p).ok()).ok_or(NOT_RUNNING)?;
    let mut pipe = None;
    for _ in 0..50 {
        match std::fs::OpenOptions::new().read(true).write(true).open(rustngo::mcp::PIPE_NAME) {
            Ok(f) => {
                pipe = Some(f);
                break;
            }
            // 231 = canal occupé (une autre requête est en cours) : on patiente
            Err(e) if e.raw_os_error() == Some(231) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(_) => return Err(NOT_RUNNING.into()),
        }
    }
    let mut pipe = pipe.ok_or("RustNgo est occupé, réessaie dans un instant.")?;
    let req = json!({"token": token.trim(), "tool": tool, "args": args});
    pipe.write_all(format!("{req}\n").as_bytes()).map_err(|_| NOT_RUNNING.to_string())?;
    let mut line = String::new();
    BufReader::new(&pipe).read_line(&mut line).map_err(|_| "Réponse illisible du navigateur.".to_string())?;
    let v: Value = serde_json::from_str(&line).map_err(|_| "Réponse illisible du navigateur.".to_string())?;
    let text = v["text"].as_str().unwrap_or("").to_string();
    if v["ok"].as_bool().unwrap_or(false) {
        Ok(text)
    } else {
        Err(text)
    }
}

fn main() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let mut backend = |tool: &str, args: &Value| call_browser(tool, args);
        if let Some(resp) = rustngo::mcp::handle_message(&line, &mut backend) {
            if writeln!(stdout, "{resp}").is_err() || stdout.flush().is_err() {
                break;
            }
        }
    }
}
