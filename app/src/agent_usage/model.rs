//! The agents' usage and plan limits, read once and shared by everything that shows them.

use std::collections::BTreeMap;
use std::sync::Arc;
#[cfg(not(target_family = "wasm"))]
use std::time::Duration;

#[cfg(not(target_family = "wasm"))]
use brasaui::r#async::Timer;
use brasaui::{Entity, ModelContext, SingletonEntity};
#[cfg(not(target_family = "wasm"))]
use chrono::Local;
use chrono::Utc;
#[cfg(not(target_family = "wasm"))]
use futures::stream::AbortHandle;

use super::collect::{UsageAgent, UsageData};
#[cfg(not(target_family = "wasm"))]
use super::collect::{UsageSources, collect};
use super::limits::{PlanLimits, codex_limits};
use super::stats::{DayStats, Totals};
#[cfg(not(target_family = "wasm"))]
use super::stats::{UsageRange, summarize, token_total};
use crate::settings::{AISettings, AISettingsChangedEvent};

/// Where Brasa keeps the Claude limit readings it has asked for, so the weekly chart has a history.
#[cfg(not(target_family = "wasm"))]
const CLAUDE_LIMITS_FILE: &str = "agent_usage_claude_limits.json";

/// Lets the app finish starting before the first read, which walks every agent's history.
#[cfg(not(target_family = "wasm"))]
const FIRST_READ_DELAY: Duration = Duration::from_secs(4);
#[cfg(not(target_family = "wasm"))]
const REFRESH_INTERVAL: Duration = Duration::from_secs(20 * 60);

#[derive(Clone, Debug, PartialEq)]
pub enum ClaudeLimitsState {
    /// The user has not allowed asking Anthropic.
    Off,
    Loading,
    Loaded(PlanLimits),
    Unavailable(String),
}

/// One agent's last seven days.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeekUsage {
    /// Oldest first, ending today.
    pub days: Vec<DayStats>,
    pub totals: Totals,
}

/// What one read of the agents' history found.
#[derive(Default)]
struct UsageSnapshot {
    data: UsageData,
    weeks: BTreeMap<UsageAgent, WeekUsage>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentUsageModelEvent {
    Updated,
}

pub struct AgentUsageModel {
    data: Option<Arc<UsageData>>,
    /// Only the agents used in the last seven days.
    weeks: BTreeMap<UsageAgent, WeekUsage>,
    loading: bool,
    codex_limits: Option<PlanLimits>,
    claude_limits: ClaudeLimitsState,
    #[cfg(not(target_family = "wasm"))]
    next_refresh: Option<AbortHandle>,
}

impl AgentUsageModel {
    pub fn new(ctx: &mut ModelContext<Self>) -> Self {
        ctx.subscribe_to_model(&AISettings::handle(ctx), |me, _, event, ctx| {
            if matches!(event, AISettingsChangedEvent::AgentUsageClaudeLimits { .. }) {
                me.refresh_claude_limits(ctx);
            }
        });
        #[cfg_attr(target_family = "wasm", allow(unused_mut))]
        let mut model = Self {
            data: None,
            weeks: BTreeMap::new(),
            loading: false,
            codex_limits: None,
            claude_limits: ClaudeLimitsState::Off,
            #[cfg(not(target_family = "wasm"))]
            next_refresh: None,
        };
        #[cfg(not(target_family = "wasm"))]
        model.schedule_refresh(FIRST_READ_DELAY, ctx);
        model
    }

    /// `None` until the history has been read for the first time.
    pub fn data(&self) -> Option<&Arc<UsageData>> {
        self.data.as_ref()
    }

    pub fn weeks(&self) -> &BTreeMap<UsageAgent, WeekUsage> {
        &self.weeks
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    pub fn codex_limits(&self) -> Option<&PlanLimits> {
        self.codex_limits.as_ref()
    }

    pub fn claude_limits(&self) -> &ClaudeLimitsState {
        &self.claude_limits
    }

    /// The plan limits known for `agent`, if it reports any.
    pub fn plan_limits(&self, agent: UsageAgent) -> Option<&PlanLimits> {
        match agent {
            UsageAgent::ClaudeCode => match &self.claude_limits {
                ClaudeLimitsState::Loaded(limits) => Some(limits),
                ClaudeLimitsState::Off
                | ClaudeLimitsState::Loading
                | ClaudeLimitsState::Unavailable(_) => None,
            },
            UsageAgent::Codex => self.codex_limits.as_ref(),
            UsageAgent::GeminiCli
            | UsageAgent::OpenCode
            | UsageAgent::Antigravity
            | UsageAgent::GrokBuild
            | UsageAgent::LocalAi => None,
        }
    }

    /// Reads the agents' history and plan limits again in the background.
    pub fn refresh(&mut self, ctx: &mut ModelContext<Self>) {
        self.refresh_claude_limits(ctx);
        if self.loading {
            return;
        }
        self.loading = true;
        ctx.emit(AgentUsageModelEvent::Updated);
        #[cfg(not(target_family = "wasm"))]
        ctx.spawn(
            async {
                tokio::task::spawn_blocking(load_usage)
                    .await
                    .unwrap_or_default()
            },
            |me, snapshot, ctx| me.set_snapshot(snapshot, ctx),
        );
        #[cfg(target_family = "wasm")]
        self.set_snapshot(UsageSnapshot::default(), ctx);
    }

    fn set_snapshot(&mut self, snapshot: UsageSnapshot, ctx: &mut ModelContext<Self>) {
        self.codex_limits = codex_limits(&snapshot.data.codex_limits, Utc::now());
        self.data = Some(Arc::new(snapshot.data));
        self.weeks = snapshot.weeks;
        self.loading = false;
        #[cfg(not(target_family = "wasm"))]
        self.schedule_refresh(REFRESH_INTERVAL, ctx);
        ctx.emit(AgentUsageModelEvent::Updated);
    }

    #[cfg(not(target_family = "wasm"))]
    fn schedule_refresh(&mut self, delay: Duration, ctx: &mut ModelContext<Self>) {
        if let Some(handle) = self.next_refresh.take() {
            handle.abort();
        }
        let handle = ctx.spawn(async move { Timer::after(delay).await }, |me, _, ctx| {
            me.refresh(ctx)
        });
        self.next_refresh = Some(handle.abort_handle());
    }

    /// Asks Anthropic for the Claude plan limits when the user turned that on.
    fn refresh_claude_limits(&mut self, ctx: &mut ModelContext<Self>) {
        if !*AISettings::as_ref(ctx).agent_usage_claude_limits {
            if self.claude_limits != ClaudeLimitsState::Off {
                self.claude_limits = ClaudeLimitsState::Off;
                ctx.emit(AgentUsageModelEvent::Updated);
            }
            return;
        }
        // Keeps showing the last reading while the next one is on its way.
        if !matches!(self.claude_limits, ClaudeLimitsState::Loaded(_)) {
            self.claude_limits = ClaudeLimitsState::Loading;
            ctx.emit(AgentUsageModelEvent::Updated);
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let history_file = brasa_core::paths::state_dir().join(CLAUDE_LIMITS_FILE);
            ctx.spawn(
                async move {
                    tokio::task::spawn_blocking(move || {
                        super::limits::fetch_claude_limits(&history_file, Utc::now())
                    })
                    .await
                    .unwrap_or_else(|_| Err("Could not ask Anthropic.".to_string()))
                },
                |me, result, ctx| {
                    me.claude_limits = match result {
                        Ok(limits) => ClaudeLimitsState::Loaded(limits),
                        Err(message) => ClaudeLimitsState::Unavailable(message),
                    };
                    ctx.emit(AgentUsageModelEvent::Updated);
                },
            );
        }
    }
}

#[cfg(not(target_family = "wasm"))]
fn load_usage() -> UsageSnapshot {
    #[cfg(feature = "local_fs")]
    let data = {
        let sources = UsageSources::detect(Some(
            crate::persistence::database_file_path_for_current_scope(),
        ));
        let commands = sources
            .brasa_databases
            .iter()
            .flat_map(|database| super::collect::read_brasa_commands(database))
            .collect();
        collect(&sources, commands)
    };
    #[cfg(not(feature = "local_fs"))]
    let data = collect(&UsageSources::detect(None), Vec::new());

    let now = Local::now();
    let weeks = enum_iterator::all::<UsageAgent>()
        .filter_map(|agent| {
            let summary = summarize(&data, UsageRange::Week, Some(agent), now);
            let was_used = token_total(&summary.totals) > 0 || summary.totals.turns > 0;
            was_used.then_some((
                agent,
                WeekUsage {
                    days: summary.days,
                    totals: summary.totals,
                },
            ))
        })
        .collect();
    UsageSnapshot { data, weeks }
}

impl Entity for AgentUsageModel {
    type Event = AgentUsageModelEvent;
}

impl SingletonEntity for AgentUsageModel {}
