//! Opens a page in a window of its own, without the tabs and address bar of a browser.

use command::blocking::Command;
use std::path::PathBuf;

const WINDOW_SIZE_ARG: &str = "--window-size=1280,860";

/// Opens `url` in a browser window made for one page. Returns `false` when no browser that makes
/// such windows could be started.
pub fn open_app_window(url: &str) -> bool {
    app_window_browsers().into_iter().any(|browser| {
        match Command::new(&browser)
            .arg(format!("--app={url}"))
            .arg(WINDOW_SIZE_ARG)
            .spawn()
        {
            Ok(mut child) => {
                // Reaps the launcher, which hands the page to a running browser and quits.
                std::thread::spawn(move || child.wait());
                true
            }
            Err(err) => {
                log::warn!("Could not open the preview in {}: {err}", browser.display());
                false
            }
        }
    })
}

/// The installed browsers that open a page in a window of its own with `--app`, preferred first.
fn app_window_browsers() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let roots = ["LOCALAPPDATA", "PROGRAMFILES", "PROGRAMFILES(X86)"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
            .collect::<Vec<_>>();
        [
            r"Google\Chrome\Application\chrome.exe",
            r"Microsoft\Edge\Application\msedge.exe",
            r"BraveSoftware\Brave-Browser\Application\brave.exe",
        ]
        .iter()
        .flat_map(|browser| roots.iter().map(move |root| root.join(browser)))
        .filter(|path| path.is_file())
        .collect()
    }
    #[cfg(target_os = "macos")]
    {
        [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
        ]
        .iter()
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .collect()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let Some(path) = std::env::var_os("PATH") else {
            return Vec::new();
        };
        let dirs = std::env::split_paths(&path).collect::<Vec<_>>();
        [
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
            "microsoft-edge",
            "brave-browser",
        ]
        .iter()
        .flat_map(|browser| dirs.iter().map(move |dir| dir.join(browser)))
        .filter(|path| path.is_file())
        .collect()
    }
}
