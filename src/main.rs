#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(any(windows, target_os = "linux"))]
mod app;

fn main() {
    // lancé par l'appli Claude : pont MCP sur l'entrée/sortie standard, sans fenêtre ni mise à jour
    if std::env::args().any(|a| a == "--mcp") {
        let mut backend = |tool: &str, args: &serde_json::Value| rustngo::mcp::call_browser(tool, args);
        rustngo::mcp::run_stdio(&mut backend);
        return;
    }
    #[cfg(any(windows, target_os = "linux"))]
    app::main();
    #[cfg(not(any(windows, target_os = "linux")))]
    eprintln!("RustNgo fonctionne sous Windows et Linux.");
}
