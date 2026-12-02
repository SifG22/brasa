//! The agents the launcher can start, the models each one offers and the command that starts them.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use enum_iterator::Sequence;
use serde::Deserialize;

use crate::terminal::CLIAgent;

/// Reasoning efforts, lowest first. Claude Code takes all of them with `--effort`.
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// The model aliases Claude Code takes with `--model`, each one meaning that family's latest model.
const CLAUDE_MODELS: [(&str, &str); 4] = [
    ("fable", "Fable"),
    ("opus", "Opus"),
    ("sonnet", "Sonnet"),
    ("haiku", "Haiku"),
];

/// How long an agent gets to list its models, which may need the network.
const LIST_MODELS_TIMEOUT: Duration = Duration::from_secs(20);

/// An agent the launcher can start with a first prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Sequence)]
pub enum LaunchAgent {
    Claude,
    Codex,
    Antigravity,
    Grok,
}

impl LaunchAgent {
    pub fn cli_agent(self) -> CLIAgent {
        match self {
            LaunchAgent::Claude => CLIAgent::Claude,
            LaunchAgent::Codex => CLIAgent::Codex,
            LaunchAgent::Antigravity => CLIAgent::Antigravity,
            LaunchAgent::Grok => CLIAgent::Grok,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            LaunchAgent::Claude => "Claude Code",
            LaunchAgent::Codex => "Codex",
            LaunchAgent::Antigravity => "Antigravity",
            LaunchAgent::Grok => "Grok Build",
        }
    }

    pub fn program(self) -> &'static str {
        match self {
            LaunchAgent::Claude => "claude",
            LaunchAgent::Codex => "codex",
            LaunchAgent::Antigravity => "agy",
            LaunchAgent::Grok => "grok",
        }
    }

    /// The flag that lets the agent act without asking for permission first.
    fn full_access_flag(self) -> &'static str {
        match self {
            LaunchAgent::Claude | LaunchAgent::Antigravity => "--dangerously-skip-permissions",
            LaunchAgent::Codex => "--dangerously-bypass-approvals-and-sandbox",
            LaunchAgent::Grok => "--always-approve",
        }
    }

    /// The flag that hands the agent a first prompt while keeping the session open, for agents
    /// that do not take it as a plain argument.
    fn prompt_flag(self) -> Option<&'static str> {
        match self {
            LaunchAgent::Antigravity => Some("-i"),
            LaunchAgent::Claude | LaunchAgent::Codex | LaunchAgent::Grok => None,
        }
    }

    fn model_flag(self) -> &'static str {
        match self {
            LaunchAgent::Claude | LaunchAgent::Antigravity => "--model",
            LaunchAgent::Codex | LaunchAgent::Grok => "-m",
        }
    }

    /// The arguments that set the reasoning effort.
    fn effort_args(self, effort: &str) -> String {
        match self {
            LaunchAgent::Codex => format!("-c model_reasoning_effort={effort}"),
            LaunchAgent::Claude | LaunchAgent::Antigravity => format!("--effort {effort}"),
            LaunchAgent::Grok => format!("--reasoning-effort {effort}"),
        }
    }

    /// The command that starts the agent with `options`, handing it `prompt` unless it is blank.
    pub fn command(self, prompt: &str, options: &LaunchOptions, is_powershell: bool) -> String {
        let mut command = self.program().to_string();
        if options.full_access {
            command.push(' ');
            command.push_str(self.full_access_flag());
        }
        if let Some(model) = options
            .model
            .as_deref()
            .filter(|model| is_plain_word(model))
        {
            command.push_str(&format!(" {} {model}", self.model_flag()));
        }
        if let Some(effort) = options
            .effort
            .as_deref()
            .filter(|effort| is_plain_word(effort))
        {
            command.push(' ');
            command.push_str(&self.effort_args(effort));
        }
        let prompt = prompt.trim();
        if !prompt.is_empty() {
            if let Some(flag) = self.prompt_flag() {
                command.push(' ');
                command.push_str(flag);
            }
            command.push(' ');
            // A leading space keeps a prompt such as "-c is broken" from being read as a flag.
            let prompt = if prompt.starts_with('-') {
                format!(" {prompt}")
            } else {
                prompt.to_string()
            };
            command.push_str(&single_quoted(&prompt, is_powershell));
        }
        command
    }
}

/// How the launcher starts an agent besides the prompt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchOptions {
    /// `None` keeps the agent's own default.
    pub model: Option<String>,
    /// `None` keeps the agent's own default.
    pub effort: Option<String>,
    /// Whether the agent may act without asking for permission first.
    pub full_access: bool,
}

/// A model an agent can run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentModel {
    /// What the agent's CLI calls it.
    pub id: String,
    pub name: String,
    /// The reasoning efforts it takes, lowest first. Empty when the launcher does not offer any.
    pub efforts: Vec<String>,
    /// Whether the agent names each effort as a model of its own, `<id>-<effort>`.
    pub effort_in_id: bool,
}

/// The effort a model whose efforts are separate models runs with when none is chosen.
pub fn default_effort(efforts: &[String]) -> Option<String> {
    efforts
        .iter()
        .find(|effort| effort.as_str() == "medium")
        .or_else(|| efforts.first())
        .cloned()
}

/// Where `effort` goes among the known efforts, unknown ones last.
fn effort_rank(effort: &str) -> usize {
    EFFORTS
        .iter()
        .position(|known| *known == effort)
        .unwrap_or(EFFORTS.len())
}

/// Whether `text` can go on a command line unquoted in every shell.
fn is_plain_word(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '/'))
        && !text.starts_with('-')
}

/// `text` as one literal shell argument, in single quotes.
///
/// bash, zsh and fish get each single quote and backslash escaped outside the quotes, since fish
/// also reads `\\` and `\'` inside them.
///
/// PowerShell doubles every character it reads as a single quote, typographic ones included.
/// Windows PowerShell 5.1 then hands the text to the agent's program in double quotes without
/// escaping the double quotes inside, so those are escaped the way programs read them. A leading
/// space makes it add those double quotes whatever the text, and a trailing one keeps a final
/// backslash from escaping the closing one.
fn single_quoted(text: &str, is_powershell: bool) -> String {
    let mut quoted = String::from("'");
    if !is_powershell {
        for c in text.chars() {
            match c {
                '\'' => quoted.push_str(r"'\''"),
                '\\' => quoted.push_str(r"'\\'"),
                _ => quoted.push(c),
            }
        }
        quoted.push('\'');
        return quoted;
    }
    if text.contains('"') {
        quoted.push(' ');
    }
    let mut backslashes = 0;
    for c in text.chars() {
        match c {
            '\\' => {
                backslashes += 1;
                quoted.push(c);
                continue;
            }
            '"' => {
                quoted.push_str(&"\\".repeat(backslashes));
                quoted.push_str("\\\"");
            }
            '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => {
                quoted.push(c);
                quoted.push(c);
            }
            _ => quoted.push(c),
        }
        backslashes = 0;
    }
    if backslashes > 0 {
        quoted.push(' ');
    }
    quoted.push('\'');
    quoted
}

/// Whether a program called `name` can be started from this process's `PATH`.
pub fn is_on_path(name: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    let extensions: &[&str] = if cfg!(windows) {
        &["exe", "cmd", "bat", "ps1"]
    } else {
        &[""]
    };
    std::env::split_paths(&path).any(|dir| {
        extensions.iter().any(|extension| {
            let mut candidate = dir.join(name);
            if !extension.is_empty() {
                candidate.set_extension(extension);
            }
            candidate.is_file()
        })
    })
}

/// The models `agent` offers on this computer, best first. Asking some agents takes a network
/// round trip, so this blocks.
pub fn load_models(agent: LaunchAgent) -> Vec<AgentModel> {
    match agent {
        LaunchAgent::Claude => CLAUDE_MODELS
            .iter()
            .map(|(id, name)| AgentModel {
                id: id.to_string(),
                name: name.to_string(),
                efforts: EFFORTS.iter().map(|effort| effort.to_string()).collect(),
                effort_in_id: false,
            })
            .collect(),
        LaunchAgent::Codex => codex_home()
            .and_then(|home| std::fs::read_to_string(home.join("models_cache.json")).ok())
            .map(|cache| parse_codex_models(&cache))
            .unwrap_or_default(),
        LaunchAgent::Antigravity => run_list_command(agent.program(), "models")
            .map(|output| parse_antigravity_models(&output))
            .unwrap_or_default(),
        LaunchAgent::Grok => run_list_command(agent.program(), "models")
            .map(|output| parse_grok_models(&output))
            .unwrap_or_default(),
    }
}

fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".codex")))
}

/// What `program argument` prints, or `None` when it cannot start or takes too long.
fn run_list_command(program: &str, argument: &str) -> Option<String> {
    let mut command = Command::new(program);
    command
        .arg(argument)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // Without this a console window flashes while the command runs.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().ok()?;
    let deadline = Instant::now() + LIST_MODELS_TIMEOUT;
    // A model list is far smaller than a pipe's buffer, so waiting before reading cannot block.
    while child.try_wait().ok()?.is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let output = child.wait_with_output().ok()?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[derive(Deserialize)]
struct CodexModelsCache {
    #[serde(default)]
    models: Vec<CodexModel>,
}

#[derive(Deserialize)]
struct CodexModel {
    slug: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    visibility: Option<String>,
    #[serde(default)]
    priority: Option<i64>,
    #[serde(default)]
    supported_reasoning_levels: Vec<CodexReasoningLevel>,
}

#[derive(Deserialize)]
struct CodexReasoningLevel {
    effort: String,
}

/// The models Codex lists in its model picker, from its `models_cache.json`.
pub(crate) fn parse_codex_models(cache: &str) -> Vec<AgentModel> {
    let Ok(cache) = serde_json::from_str::<CodexModelsCache>(cache) else {
        return Vec::new();
    };
    let mut models: Vec<CodexModel> = cache
        .models
        .into_iter()
        .filter(|model| model.visibility.as_deref() == Some("list"))
        .collect();
    models.sort_by_key(|model| model.priority.unwrap_or(i64::MAX));
    models
        .into_iter()
        .map(|model| AgentModel {
            name: model.display_name.unwrap_or_else(|| model.slug.clone()),
            id: model.slug,
            efforts: model
                .supported_reasoning_levels
                .into_iter()
                .map(|level| level.effort)
                .collect(),
            effort_in_id: false,
        })
        .collect()
}

/// The models in the output of `agy models`: one per line, its id and name split by a tab. Each
/// effort of a model is listed as a model of its own, such as `gemini-4-neon-high` named
/// "Gemini 4 Neon (High)", so those become one model with its efforts.
pub(crate) fn parse_antigravity_models(output: &str) -> Vec<AgentModel> {
    let mut models: Vec<AgentModel> = Vec::new();
    for line in output.lines() {
        let Some((id, name)) = line.split_once('\t') else {
            continue;
        };
        let (id, name) = (id.trim(), name.trim());
        if id.is_empty() {
            continue;
        }
        let name = if name.is_empty() { id } else { name };
        let split = name
            .strip_suffix(')')
            .and_then(|name| name.rsplit_once(" ("))
            .and_then(|(base_name, effort)| {
                let effort = effort.to_lowercase();
                let base_id = id.strip_suffix(&format!("-{effort}"))?;
                Some((base_id, base_name, effort))
            });
        match split {
            Some((base_id, base_name, effort)) => {
                match models.iter_mut().find(|model| model.id == base_id) {
                    Some(model) => model.efforts.push(effort),
                    None => models.push(AgentModel {
                        id: base_id.to_string(),
                        name: base_name.to_string(),
                        efforts: vec![effort],
                        effort_in_id: true,
                    }),
                }
            }
            None => models.push(AgentModel {
                id: id.to_string(),
                name: name.to_string(),
                efforts: Vec::new(),
                effort_in_id: false,
            }),
        }
    }
    for model in &mut models {
        model.efforts.sort_by_key(|effort| effort_rank(effort));
    }
    models
}

/// The models in the output of `grok models`: the lines under "Available models:", the default
/// one marked with `*` and "(default)".
pub(crate) fn parse_grok_models(output: &str) -> Vec<AgentModel> {
    output
        .lines()
        .skip_while(|line| !line.trim_start().starts_with("Available models"))
        .skip(1)
        .filter_map(|line| {
            let id = line
                .trim()
                .trim_start_matches('*')
                .trim()
                .trim_end_matches("(default)")
                .trim();
            (!id.is_empty() && !id.contains(char::is_whitespace)).then(|| AgentModel {
                id: id.to_string(),
                name: id.to_string(),
                efforts: Vec::new(),
                effort_in_id: false,
            })
        })
        .collect()
}

/// `path` with the home folder shortened to `~`.
pub fn display_path(path: &Path) -> String {
    match dirs::home_dir().and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", rest.to_string_lossy().replace('\\', "/")),
        None => path.to_string_lossy().into_owned(),
    }
}

#[cfg(test)]
#[path = "catalog_tests.rs"]
mod tests;
