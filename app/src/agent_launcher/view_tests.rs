use super::{capitalized, model_label};
use crate::agent_launcher::AgentLauncherModel;
use crate::agent_launcher::catalog::LaunchAgent;

#[test]
fn efforts_are_shown_capitalized() {
    assert_eq!(capitalized("xhigh"), "Xhigh");
    assert_eq!(capitalized(""), "");
}

#[test]
fn an_agent_without_a_chosen_model_shows_its_default() {
    assert_eq!(
        model_label(&AgentLauncherModel::default(), LaunchAgent::Claude),
        "Default model"
    );
}
