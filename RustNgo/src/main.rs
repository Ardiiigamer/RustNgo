#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod app;

fn main() {
    #[cfg(windows)]
    app::main();
    #[cfg(not(windows))]
    eprintln!("RustNgo fonctionne uniquement sous Windows.");
}
