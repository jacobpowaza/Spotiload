fn main() {
    // No commands are exposed to the web view; the app's own commands call this from Rust.
    tauri_plugin::Builder::new(&[]).ios_path("ios").build();
}
