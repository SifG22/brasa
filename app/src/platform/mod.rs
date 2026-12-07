#[cfg(target_os = "macos")]
pub mod mac;
#[cfg(target_family = "wasm")]
pub mod wasm;
#[cfg(windows)]
pub mod windows;

pub fn init() {
    #[cfg(target_family = "wasm")]
    wasm::init();
}

/// Whether the operating system is ending the session (shutting down, restarting or signing out).
/// Windows may then end the shells before Brasa, which must not take that for the user closing
/// them.
pub fn is_session_ending() -> bool {
    #[cfg(windows)]
    {
        windows::is_session_ending()
    }
    #[cfg(not(windows))]
    {
        false
    }
}
