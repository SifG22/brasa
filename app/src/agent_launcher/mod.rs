//! The "New session" page, which asks what to build and starts an AI agent with that prompt.

mod catalog;
mod model;
mod view;

pub use catalog::LaunchAgent;
pub use model::AgentLauncherModel;
pub use view::{AgentLauncherView, AgentLauncherViewEvent};
