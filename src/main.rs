#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod config;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod ui;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    if let Err(message) = app::run() {
        app::show_startup_error(&message);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Trans 只支持 Windows 10 / 11");
}
