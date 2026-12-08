//! The Cargo desktop launcher. `nsh run` and `nsh package` mount the same root.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn main() -> impl std::process::Termination {
    wow618::app::run()
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
compile_error!("Run this binary on Windows or Linux.");
