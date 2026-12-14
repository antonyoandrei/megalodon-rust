#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
include!("setup.rs");

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("El instalador de Windows solo puede usarse en Windows.");
    std::process::ExitCode::FAILURE
}
