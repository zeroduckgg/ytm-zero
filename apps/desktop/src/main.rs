#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod system;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    ytm_update::cleanup(); // sisa versi lama setelah pembaruan
    let base = std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("ytm-pribadi");
    #[cfg(windows)]
    return ytm_ui::run_with(&dir, system::install);
    #[cfg(not(windows))]
    ytm_ui::run(&dir)
}
