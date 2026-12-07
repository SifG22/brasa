//! The web project in a folder and the command that runs its dev server.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use serde::Deserialize;

/// How many folders above the session's folder a `package.json` is looked for in.
const MAX_PARENT_LEVELS: usize = 6;
/// How many ports from the framework's own are tried before giving up on finding a free one.
const PORT_ATTEMPTS: u16 = 50;
const CONNECT_TIMEOUT: Duration = Duration::from_millis(150);
/// The scripts that start a dev server, preferred first.
const DEV_SCRIPTS: [&str; 4] = ["dev", "start", "develop", "serve"];
/// Programs that run the rest of their command line, which a script may put before its CLI.
const COMMAND_WRAPPERS: [&str; 6] = ["cross-env", "env", "npx", "bunx", "exec", "dotenv"];

/// Where a dev server says it serves, as most of them print it once they listen.
static LOCAL_URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"https?://(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1\]):(\d{2,5})(/[^\s'\x22]*)?")
        .expect("valid regex")
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevFramework {
    Astro,
    Next,
    Nuxt,
    SvelteKit,
    ReactRouter,
    Angular,
    Gatsby,
    Docusaurus,
    Eleventy,
    Vite,
    Other,
}

impl DevFramework {
    pub fn display_name(self) -> &'static str {
        match self {
            DevFramework::Astro => "Astro",
            DevFramework::Next => "Next.js",
            DevFramework::Nuxt => "Nuxt",
            DevFramework::SvelteKit => "SvelteKit",
            DevFramework::ReactRouter => "React Router",
            DevFramework::Angular => "Angular",
            DevFramework::Gatsby => "Gatsby",
            DevFramework::Docusaurus => "Docusaurus",
            DevFramework::Eleventy => "Eleventy",
            DevFramework::Vite => "Vite",
            DevFramework::Other => "Dev server",
        }
    }

    /// The port its dev server takes unless told otherwise.
    pub fn default_port(self) -> u16 {
        match self {
            DevFramework::Astro => 4321,
            DevFramework::SvelteKit | DevFramework::ReactRouter | DevFramework::Vite => 5173,
            DevFramework::Angular => 4200,
            DevFramework::Gatsby => 8000,
            DevFramework::Eleventy => 8080,
            DevFramework::Next | DevFramework::Nuxt | DevFramework::Docusaurus => 3000,
            DevFramework::Other => 3000,
        }
    }

    /// The framework of a project with `dependencies`, the more specific ones first since most of
    /// them also depend on Vite.
    fn from_dependencies(dependencies: &BTreeMap<String, serde_json::Value>) -> Self {
        let has = |name: &str| dependencies.contains_key(name);
        if has("astro") {
            DevFramework::Astro
        } else if has("next") {
            DevFramework::Next
        } else if has("nuxt") {
            DevFramework::Nuxt
        } else if has("@sveltejs/kit") {
            DevFramework::SvelteKit
        } else if has("@react-router/dev") || has("@remix-run/dev") {
            DevFramework::ReactRouter
        } else if has("@angular/core") {
            DevFramework::Angular
        } else if has("gatsby") {
            DevFramework::Gatsby
        } else if has("@docusaurus/core") {
            DevFramework::Docusaurus
        } else if has("@11ty/eleventy") {
            DevFramework::Eleventy
        } else if has("vite") {
            DevFramework::Vite
        } else {
            DevFramework::Other
        }
    }

    /// The programs its dev script runs, all of which take `--port`.
    fn clis(self) -> &'static [&'static str] {
        match self {
            DevFramework::Astro => &["astro"],
            DevFramework::Next => &["next"],
            DevFramework::Nuxt => &["nuxt", "nuxi"],
            DevFramework::SvelteKit | DevFramework::Vite => &["vite"],
            DevFramework::ReactRouter => &["react-router", "remix", "vite"],
            DevFramework::Angular => &["ng"],
            DevFramework::Gatsby => &["gatsby"],
            DevFramework::Docusaurus => &["docusaurus"],
            DevFramework::Eleventy => &["eleventy"],
            DevFramework::Other => &[],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageManager {
    Npm,
    Pnpm,
    Yarn,
    Bun,
}

impl PackageManager {
    fn program(self) -> &'static str {
        match self {
            PackageManager::Npm => "npm",
            PackageManager::Pnpm => "pnpm",
            PackageManager::Yarn => "yarn",
            PackageManager::Bun => "bun",
        }
    }

    /// The package manager a `packageManager` field such as `pnpm@9.1.0` names.
    fn from_field(field: &str) -> Option<Self> {
        match field.split('@').next()? {
            "npm" => Some(PackageManager::Npm),
            "pnpm" => Some(PackageManager::Pnpm),
            "yarn" => Some(PackageManager::Yarn),
            "bun" => Some(PackageManager::Bun),
            _ => None,
        }
    }

    /// The package manager whose lockfile is in `dir`.
    fn from_lockfile(dir: &Path) -> Option<Self> {
        [
            ("pnpm-lock.yaml", PackageManager::Pnpm),
            ("yarn.lock", PackageManager::Yarn),
            ("bun.lock", PackageManager::Bun),
            ("bun.lockb", PackageManager::Bun),
            ("package-lock.json", PackageManager::Npm),
        ]
        .into_iter()
        .find(|(lockfile, _)| dir.join(lockfile).is_file())
        .map(|(_, manager)| manager)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackageJson {
    #[serde(default)]
    scripts: BTreeMap<String, String>,
    #[serde(default)]
    dependencies: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    dev_dependencies: BTreeMap<String, serde_json::Value>,
    package_manager: Option<String>,
}

/// A Node web project whose dev server Brasa can start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevProject {
    /// The folder with its `package.json`.
    pub root: PathBuf,
    pub framework: DevFramework,
    pub package_manager: PackageManager,
    /// The `package.json` script that starts the dev server.
    pub script: String,
    /// Whether that script runs the framework's CLI last, so `--port` reaches it.
    pub takes_port: bool,
    /// Whether its packages are not installed yet.
    pub needs_install: bool,
}

impl DevProject {
    /// The project `dir` is in, looking up through its parent folders.
    pub fn find(dir: &Path) -> Option<Self> {
        dir.ancestors()
            .take(MAX_PARENT_LEVELS + 1)
            .find_map(Self::at)
    }

    /// The project whose `package.json` is in `root`, when it has a dev server script.
    fn at(root: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(root.join("package.json")).ok()?;
        Self::from_package_json(root, &text)
    }

    fn from_package_json(root: &Path, text: &str) -> Option<Self> {
        let package: PackageJson = serde_json::from_str(text).ok()?;
        let (script, command) = DEV_SCRIPTS
            .iter()
            .find_map(|name| Some((*name, package.scripts.get(*name)?)))?;
        let mut dependencies = package.dependencies;
        dependencies.extend(package.dev_dependencies);
        let framework = DevFramework::from_dependencies(&dependencies);
        let package_manager = package
            .package_manager
            .as_deref()
            .and_then(PackageManager::from_field)
            .or_else(|| {
                root.ancestors()
                    .take(MAX_PARENT_LEVELS + 1)
                    .find_map(PackageManager::from_lockfile)
            })
            .unwrap_or(PackageManager::Npm);
        Some(Self {
            root: root.to_path_buf(),
            framework,
            package_manager,
            script: script.to_string(),
            takes_port: runs_last(command, framework.clis()),
            needs_install: !root.join("node_modules").is_dir(),
        })
    }

    /// The command that installs the packages when they are missing and starts the dev server on
    /// `port`. `program` turns a package manager's name into what the shell should run.
    pub fn command(
        &self,
        port: u16,
        is_powershell: bool,
        program: impl Fn(&str) -> String,
    ) -> String {
        let manager = program(self.package_manager.program());
        let mut run = format!("{manager} run {}", self.script);
        if self.takes_port {
            // npm hands a script only the arguments after `--`; the others hand it them all.
            // PowerShell would drop a bare `--` on its way to npm's PowerShell script.
            if self.package_manager == PackageManager::Npm {
                run.push_str(if is_powershell { " '--'" } else { " --" });
            }
            run.push_str(&format!(" --port {port}"));
        }
        if !self.needs_install {
            return run;
        }
        let install = format!("{manager} install");
        if is_powershell {
            // Windows PowerShell 5.1 has no `&&`.
            format!("{install}; if ($?) {{ {run} }}")
        } else {
            format!("{install} && {run}")
        }
    }
}

/// What a shell runs to start `program`, a package manager. PowerShell gets its `.cmd` launcher
/// when there is one, since the `.ps1` one only runs where PowerShell allows scripts.
pub fn shell_program(program: &str, is_powershell: bool) -> String {
    let launcher = format!("{program}.cmd");
    let has_launcher = cfg!(windows)
        && is_powershell
        && std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path).any(|dir| dir.join(&launcher).is_file())
        });
    if has_launcher {
        launcher
    } else {
        program.to_string()
    }
}

/// Whether the last command of `script` runs one of `clis`, so arguments added at its end reach
/// that program.
fn runs_last(script: &str, clis: &[&str]) -> bool {
    let last_command = script
        .split(['&', ';', '|'])
        .rfind(|command| !command.trim().is_empty())
        .unwrap_or_default();
    let program = last_command
        .split_whitespace()
        .find(|word| !word.contains('=') && !COMMAND_WRAPPERS.contains(word) && *word != "--");
    program.is_some_and(|program| {
        let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
        clis.contains(&name)
    })
}

/// The first local address a dev server printed in `output`, with `localhost` as its host.
pub fn local_url_in(output: &str) -> Option<(String, u16)> {
    let captures = LOCAL_URL.captures(output)?;
    let port = captures.get(1)?.as_str().parse().ok()?;
    let path = captures.get(2).map_or("/", |path| path.as_str());
    Some((format!("http://localhost:{port}{path}"), port))
}

/// Whether something answers on `port` of this computer, over IPv4 or IPv6.
pub fn is_listening(port: u16) -> bool {
    [
        SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
    ]
    .iter()
    .any(|address| TcpStream::connect_timeout(address, CONNECT_TIMEOUT).is_ok())
}

/// The first port from `preferred` that nothing listens on and that is not in `taken`.
pub fn free_port(preferred: u16, taken: &[u16]) -> u16 {
    (0..PORT_ATTEMPTS)
        .filter_map(|offset| preferred.checked_add(offset))
        .find(|port| {
            !taken.contains(port)
                && !is_listening(*port)
                && TcpListener::bind((Ipv4Addr::LOCALHOST, *port)).is_ok()
        })
        .unwrap_or(preferred)
}

#[cfg(test)]
#[path = "project_tests.rs"]
mod tests;
