//! Starts the dev server of a web project beside the session and shows its page once it answers,
//! in a pane beside the session where pages can be shown inside panes, else in a window of its own.

pub mod embedded;
mod project;
mod web_pane;
mod window;

use std::path::{Path, PathBuf};
use std::time::Duration;

use instant::Instant;

use brasaui::r#async::Timer;
use brasaui::{
    AppContext, Entity, ModelContext, SingletonEntity, ViewHandle, WeakViewHandle, WindowId,
};

pub use project::{DevProject, free_port, shell_program};
use project::{is_listening, local_url_in};
pub use web_pane::{WebPaneEvent, WebPaneView};
pub use window::open_app_window;

use crate::terminal::TerminalView;

/// How often a starting server is looked at.
const STARTING_POLL: Duration = Duration::from_millis(700);
/// How often a running server is checked to still answer.
const RUNNING_POLL: Duration = Duration::from_secs(4);
/// How long a server gets to answer, longer when its packages are installed first.
const START_TIMEOUT: Duration = Duration::from_secs(180);
const INSTALL_TIMEOUT: Duration = Duration::from_secs(900);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevServerStatus {
    Starting,
    Running,
    /// It stopped answering, or never did, while its terminal is still open.
    Stopped,
}

/// A dev server started by the Preview button.
pub struct DevServer {
    pub project: DevProject,
    /// The port it was told to take, or the one it said it took.
    pub port: u16,
    /// The page it said it serves, once it has.
    url: Option<String>,
    pub status: DevServerStatus,
    /// The window whose Preview button started it.
    pub window_id: WindowId,
    terminal: WeakViewHandle<TerminalView>,
    command: String,
    started_at: Instant,
}

impl DevServer {
    pub fn page_url(&self) -> String {
        self.url
            .clone()
            .unwrap_or_else(|| format!("http://localhost:{}/", self.port))
    }

    /// The port to knock on to learn whether it answers, when it can be known.
    fn port_to_probe(&self) -> Option<u16> {
        (self.url.is_some() || self.project.takes_port).then_some(self.port)
    }

    /// The terminal it runs in.
    pub fn terminal(&self) -> &WeakViewHandle<TerminalView> {
        &self.terminal
    }

    fn has_timed_out(&self) -> bool {
        let timeout = if self.project.needs_install {
            INSTALL_TIMEOUT
        } else {
            START_TIMEOUT
        };
        self.started_at.elapsed() > timeout
    }
}

/// Opens `url` in a window of its own, or in the default browser when that can't be done.
pub fn open_page(url: &str, ctx: &AppContext) {
    if !open_app_window(url) {
        ctx.open_url(url);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DevPreviewEvent {
    Updated,
    /// The server of the project at this root started answering, so its page can be shown.
    PageReady(PathBuf),
}

#[derive(Default)]
pub struct DevPreviewModel {
    servers: Vec<DevServer>,
    is_polling: bool,
}

impl DevPreviewModel {
    /// The server of the project `dir` is in.
    pub fn server_for(&self, dir: &Path) -> Option<&DevServer> {
        self.servers
            .iter()
            .filter(|server| dir.starts_with(&server.project.root))
            .max_by_key(|server| server.project.root.components().count())
    }

    /// The server of the project at `root`.
    pub fn server_at(&self, root: &Path) -> Option<&DevServer> {
        self.servers
            .iter()
            .find(|server| server.project.root == root)
    }

    /// The server started last from `window_id`.
    pub fn latest_in_window(&self, window_id: WindowId) -> Option<&DevServer> {
        self.servers
            .iter()
            .rev()
            .find(|server| server.window_id == window_id)
    }

    /// The ports the servers take or will take.
    pub fn ports(&self) -> Vec<u16> {
        self.servers.iter().map(|server| server.port).collect()
    }

    /// Follows a server of `project` on `port` that `terminal` starts with `command`, and opens
    /// its page once it answers.
    pub fn add(
        &mut self,
        project: DevProject,
        port: u16,
        command: String,
        terminal: &ViewHandle<TerminalView>,
        window_id: WindowId,
        ctx: &mut ModelContext<Self>,
    ) {
        self.servers
            .retain(|server| server.project.root != project.root);
        self.servers.push(DevServer {
            project,
            port,
            url: None,
            status: DevServerStatus::Starting,
            window_id,
            terminal: terminal.downgrade(),
            command,
            started_at: Instant::now(),
        });
        ctx.emit(DevPreviewEvent::Updated);
        self.schedule_poll(ctx);
    }

    /// Marks the stopped server of `root` as starting again, returning its terminal and the command
    /// to run there.
    pub fn restart(
        &mut self,
        root: &Path,
        ctx: &mut ModelContext<Self>,
    ) -> Option<(ViewHandle<TerminalView>, String)> {
        let server = self
            .servers
            .iter_mut()
            .find(|server| server.project.root == root)?;
        let terminal = server.terminal.upgrade(ctx)?;
        server.status = DevServerStatus::Starting;
        server.url = None;
        server.started_at = Instant::now();
        let command = server.command.clone();
        ctx.emit(DevPreviewEvent::Updated);
        self.schedule_poll(ctx);
        Some((terminal, command))
    }

    fn schedule_poll(&mut self, ctx: &mut ModelContext<Self>) {
        if self.is_polling || self.servers.is_empty() {
            return;
        }
        let delay = if self
            .servers
            .iter()
            .any(|server| server.status == DevServerStatus::Starting)
        {
            STARTING_POLL
        } else {
            RUNNING_POLL
        };
        self.is_polling = true;
        ctx.spawn(async move { Timer::after(delay).await }, |me, _, ctx| {
            me.poll(ctx)
        });
    }

    fn poll(&mut self, ctx: &mut ModelContext<Self>) {
        let count = self.servers.len();
        self.servers
            .retain(|server| server.terminal.upgrade(ctx).is_some());
        let mut changed = self.servers.len() != count;

        for server in &mut self.servers {
            if server.status != DevServerStatus::Starting {
                continue;
            }
            if server.has_timed_out() {
                server.status = DevServerStatus::Stopped;
                changed = true;
                continue;
            }
            if server.url.is_none()
                && let Some(terminal) = server.terminal.upgrade(ctx)
            {
                let output = terminal
                    .as_ref(ctx)
                    .model
                    .lock()
                    .block_list()
                    .active_block()
                    .output_to_string();
                if let Some((url, port)) = local_url_in(&output) {
                    server.url = Some(url);
                    server.port = port;
                }
            }
        }
        if changed {
            ctx.emit(DevPreviewEvent::Updated);
        }

        // Stopped servers are still knocked on, since a server that missed a knock while it
        // restarted answers again by itself.
        let probes = self
            .servers
            .iter()
            .filter_map(|server| Some((server.project.root.clone(), server.port_to_probe()?)))
            .collect::<Vec<_>>();
        if probes.is_empty() || cfg!(target_family = "wasm") {
            self.is_polling = false;
            self.schedule_poll(ctx);
            return;
        }
        #[cfg(not(target_family = "wasm"))]
        ctx.spawn(
            async move {
                tokio::task::spawn_blocking(move || {
                    probes
                        .into_iter()
                        .map(|(root, port)| (root, port, is_listening(port)))
                        .collect::<Vec<_>>()
                })
                .await
                .unwrap_or_default()
            },
            |me, answers, ctx| {
                me.apply_answers(answers, ctx);
                me.is_polling = false;
                me.schedule_poll(ctx);
            },
        );
    }

    fn apply_answers(&mut self, answers: Vec<(PathBuf, u16, bool)>, ctx: &mut ModelContext<Self>) {
        let mut changed = false;
        for (root, port, is_answering) in answers {
            let Some(server) = self
                .servers
                .iter_mut()
                .find(|server| server.project.root == root && server.port == port)
            else {
                continue;
            };
            match (server.status, is_answering) {
                (DevServerStatus::Starting, true) => {
                    server.status = DevServerStatus::Running;
                    if embedded::is_supported() {
                        ctx.emit(DevPreviewEvent::PageReady(root.clone()));
                    } else {
                        open_page(&server.page_url(), ctx);
                    }
                    changed = true;
                }
                (DevServerStatus::Running, false) => {
                    server.status = DevServerStatus::Stopped;
                    changed = true;
                }
                (DevServerStatus::Stopped, true) => {
                    server.status = DevServerStatus::Running;
                    changed = true;
                }
                (DevServerStatus::Starting, false)
                | (DevServerStatus::Running, true)
                | (DevServerStatus::Stopped, false) => {}
            }
        }
        if changed {
            ctx.emit(DevPreviewEvent::Updated);
        }
    }
}

impl Entity for DevPreviewModel {
    type Event = DevPreviewEvent;
}

impl SingletonEntity for DevPreviewModel {}
