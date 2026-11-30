#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(windows)]
mod audio;
mod border;
mod cardsize;
mod keys;
mod library;
mod model;
mod soundvol;
mod textedit;
mod update;
mod watcher;
#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() {
    ui::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Echopad is a Windows app; build it on Windows (MSVC toolchain).");
}
