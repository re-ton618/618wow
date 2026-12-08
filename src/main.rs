//! The Cargo desktop launcher: a subcommand runs on the command line
//! (`618wow update --all`), anything else opens the window. `nsh run` and
//! `nsh package` mount the same root.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn main() -> std::process::ExitCode {
    if let Some(code) = wow618::cli() {
        return code;
    }
    std::process::Termination::report(wow618::app::run())
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
compile_error!("Run this binary on Windows or Linux.");
