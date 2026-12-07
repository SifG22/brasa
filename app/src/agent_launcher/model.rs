//! What the launcher pages share: the agents on this computer, their models and the last choices.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use brasaui::{Entity, ModelContext, SingletonEntity};
use enum_iterator::all;

use super::catalog::{AgentModel, LaunchAgent, LaunchOptions, default_effort};
#[cfg(not(target_family = "wasm"))]
use super::catalog::{is_on_path, load_models};

/// How long the agents and their models are trusted before a new launcher page looks again.
const RELOAD_AFTER: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentLauncherModelEvent {
    Updated,
}

pub struct AgentLauncherModel {
    /// The agents found on this computer.
    installed: Vec<LaunchAgent>,
    models: HashMap<LaunchAgent, Vec<AgentModel>>,
    loaded_at: Option<Instant>,
    looking_for_agents: bool,
    /// The agents whose models are still being asked for.
    loading_models: HashSet<LaunchAgent>,
    selected: LaunchAgent,
    /// The agents that also get the prompt, each in a pane of its own beside the selected one.
    companions: Vec<LaunchAgent>,
    /// The model and effort last chosen for each agent.
    choices: HashMap<LaunchAgent, LaunchOptions>,
    full_access: bool,
}

impl Default for AgentLauncherModel {
    fn default() -> Self {
        Self {
            installed: Vec::new(),
            models: HashMap::new(),
            loaded_at: None,
            looking_for_agents: false,
            loading_models: HashSet::new(),
            selected: LaunchAgent::Claude,
            companions: Vec::new(),
            choices: HashMap::new(),
            full_access: false,
        }
    }
}

impl AgentLauncherModel {
    /// The agents installed on this computer, or every agent when none was found.
    pub fn agents(&self) -> Vec<LaunchAgent> {
        if self.installed.is_empty() {
            all::<LaunchAgent>().collect()
        } else {
            self.installed.clone()
        }
    }

    pub fn selected(&self) -> LaunchAgent {
        self.selected
    }

    /// The agents that run the prompt beside the selected one, in the order they were picked.
    pub fn companions(&self) -> Vec<LaunchAgent> {
        let agents = self.agents();
        self.companions
            .iter()
            .copied()
            .filter(|agent| *agent != self.selected && agents.contains(agent))
            .collect()
    }

    pub fn is_companion(&self, agent: LaunchAgent) -> bool {
        self.companions().contains(&agent)
    }

    pub fn models(&self, agent: LaunchAgent) -> &[AgentModel] {
        self.models
            .get(&agent)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Whether the models of `agent` may still arrive.
    pub fn is_loading(&self, agent: LaunchAgent) -> bool {
        self.looking_for_agents || self.loading_models.contains(&agent)
    }

    pub fn full_access(&self) -> bool {
        self.full_access
    }

    /// What `agent` would be started with.
    pub fn options(&self, agent: LaunchAgent) -> LaunchOptions {
        let mut options = self.choices.get(&agent).cloned().unwrap_or_default();
        options.full_access = self.full_access;
        if let Some(model) = self.chosen_model(agent)
            && model.effort_in_id
        {
            options.model = Some(match self.effort(agent) {
                Some(effort) => format!("{}-{effort}", model.id),
                None => model.id.clone(),
            });
            options.effort = None;
        }
        options
    }

    /// The effort the user chose for `agent`, if any.
    pub fn chosen_effort(&self, agent: LaunchAgent) -> Option<&str> {
        self.choices.get(&agent)?.effort.as_deref()
    }

    /// The effort `agent` runs with: the chosen one, or the one its chosen model needs to be
    /// named.
    pub fn effort(&self, agent: LaunchAgent) -> Option<String> {
        if let Some(effort) = self.chosen_effort(agent) {
            return Some(effort.to_string());
        }
        let model = self.chosen_model(agent)?;
        if model.effort_in_id {
            default_effort(&model.efforts)
        } else {
            None
        }
    }

    /// The chosen model of `agent`, when it is still one the agent offers.
    pub fn chosen_model(&self, agent: LaunchAgent) -> Option<&AgentModel> {
        let id = self.choices.get(&agent)?.model.as_deref()?;
        self.models(agent).iter().find(|model| model.id == id)
    }

    /// The efforts the launcher offers for `agent` with its chosen model.
    pub fn efforts(&self, agent: LaunchAgent) -> Vec<String> {
        match self.chosen_model(agent) {
            Some(model) => model.efforts.clone(),
            // With the default model, the efforts every model of the agent takes.
            None => {
                let models = self.models(agent);
                let Some(first) = models.first() else {
                    return Vec::new();
                };
                first
                    .efforts
                    .iter()
                    .filter(|effort| models.iter().all(|model| model.efforts.contains(effort)))
                    .cloned()
                    .collect()
            }
        }
    }

    /// Looks for the agents and their models in the background, unless that was done recently.
    pub fn refresh_if_stale(&mut self, ctx: &mut ModelContext<Self>) {
        let is_fresh = self
            .loaded_at
            .is_some_and(|loaded_at| loaded_at.elapsed() < RELOAD_AFTER);
        if self.looking_for_agents || !self.loading_models.is_empty() || is_fresh {
            return;
        }
        self.loaded_at = Some(Instant::now());
        self.looking_for_agents = true;
        ctx.emit(AgentLauncherModelEvent::Updated);
        #[cfg(not(target_family = "wasm"))]
        ctx.spawn(
            async {
                tokio::task::spawn_blocking(|| {
                    all::<LaunchAgent>()
                        .filter(|agent| is_on_path(agent.program()))
                        .collect()
                })
                .await
                .unwrap_or_default()
            },
            |me, installed, ctx| me.set_installed(installed, ctx),
        );
        #[cfg(target_family = "wasm")]
        self.set_installed(Vec::new(), ctx);
    }

    fn set_installed(&mut self, installed: Vec<LaunchAgent>, ctx: &mut ModelContext<Self>) {
        self.installed = installed;
        self.looking_for_agents = false;
        let agents = self.agents();
        if !agents.contains(&self.selected)
            && let Some(first) = agents.first()
        {
            self.selected = *first;
        }
        #[cfg(not(target_family = "wasm"))]
        for agent in self.installed.clone() {
            self.loading_models.insert(agent);
            ctx.spawn(
                async move {
                    tokio::task::spawn_blocking(move || load_models(agent))
                        .await
                        .unwrap_or_default()
                },
                move |me, models, ctx| {
                    me.loading_models.remove(&agent);
                    me.models.insert(agent, models);
                    ctx.emit(AgentLauncherModelEvent::Updated);
                },
            );
        }
        ctx.emit(AgentLauncherModelEvent::Updated);
    }

    pub fn select(&mut self, agent: LaunchAgent, ctx: &mut ModelContext<Self>) {
        self.selected = agent;
        self.companions.retain(|companion| *companion != agent);
        ctx.emit(AgentLauncherModelEvent::Updated);
    }

    /// Adds `agent` to the agents that run the prompt beside the selected one, or takes it out.
    pub fn toggle_companion(&mut self, agent: LaunchAgent, ctx: &mut ModelContext<Self>) {
        if self.companions.contains(&agent) {
            self.companions.retain(|companion| *companion != agent);
        } else if agent != self.selected {
            self.companions.push(agent);
        }
        ctx.emit(AgentLauncherModelEvent::Updated);
    }

    /// Selects the agent `step` places after the selected one, wrapping around.
    pub fn cycle(&mut self, step: isize, ctx: &mut ModelContext<Self>) {
        let agents = self.agents();
        let current = agents
            .iter()
            .position(|agent| *agent == self.selected)
            .unwrap_or(0) as isize;
        let selected = agents[(current + step).rem_euclid(agents.len() as isize) as usize];
        self.selected = selected;
        self.companions.retain(|companion| *companion != selected);
        ctx.emit(AgentLauncherModelEvent::Updated);
    }

    pub fn set_model(
        &mut self,
        agent: LaunchAgent,
        model: Option<String>,
        ctx: &mut ModelContext<Self>,
    ) {
        self.choices.entry(agent).or_default().model = model;
        let efforts = self.efforts(agent);
        let choice = self.choices.entry(agent).or_default();
        if choice
            .effort
            .as_ref()
            .is_some_and(|effort| !efforts.contains(effort))
        {
            choice.effort = None;
        }
        ctx.emit(AgentLauncherModelEvent::Updated);
    }

    pub fn set_effort(
        &mut self,
        agent: LaunchAgent,
        effort: Option<String>,
        ctx: &mut ModelContext<Self>,
    ) {
        self.choices.entry(agent).or_default().effort = effort;
        ctx.emit(AgentLauncherModelEvent::Updated);
    }

    pub fn toggle_full_access(&mut self, ctx: &mut ModelContext<Self>) {
        self.full_access = !self.full_access;
        ctx.emit(AgentLauncherModelEvent::Updated);
    }
}

impl Entity for AgentLauncherModel {
    type Event = AgentLauncherModelEvent;
}

impl SingletonEntity for AgentLauncherModel {}
