//! Pont entre l'appli Claude (MCP sur stdio) et le navigateur RustNgo (canal nommé local).
//! Remplacé par « RustNgo.exe --mcp » (mis à jour avec le navigateur) ; gardé pour les configurations existantes.

fn main() {
    let mut backend = |tool: &str, args: &serde_json::Value| rustngo::mcp::call_browser(tool, args);
    rustngo::mcp::run_stdio(&mut backend);
}
