use std::path::PathBuf;

use brasaui::{AppContext, ModelHandle, View, ViewContext, ViewHandle};

use super::view::PaneView;
use super::{
    DetachType, PaneConfiguration, PaneContent, PaneGroup, PaneId, ShareableLink,
    ShareableLinkError,
};
use crate::agent_launcher::{AgentLauncherView, AgentLauncherViewEvent};
use crate::app_state::{AgentLauncherPaneSnapshot, LeafContents};

pub struct AgentLauncherPane {
    view: ViewHandle<PaneView<AgentLauncherView>>,
    pane_configuration: ModelHandle<PaneConfiguration>,
}

impl AgentLauncherPane {
    /// A launcher for a session in `cwd` whose shell is PowerShell or not.
    pub fn new<V: View>(
        cwd: Option<PathBuf>,
        is_powershell: bool,
        ctx: &mut ViewContext<V>,
    ) -> Self {
        let launcher_view =
            ctx.add_typed_action_view(|ctx| AgentLauncherView::new(cwd, is_powershell, ctx));
        let pane_configuration = launcher_view.as_ref(ctx).pane_configuration();
        let view = ctx.add_typed_action_view(|ctx| {
            let pane_id = PaneId::from_agent_launcher_pane_ctx(ctx);
            PaneView::new(pane_id, launcher_view, (), pane_configuration.clone(), ctx)
        });
        Self {
            view,
            pane_configuration,
        }
    }

    fn launcher_view(&self, ctx: &AppContext) -> ViewHandle<AgentLauncherView> {
        self.view.as_ref(ctx).child(ctx)
    }

    pub fn launcher_snapshot(&self, ctx: &AppContext) -> AgentLauncherPaneSnapshot {
        self.launcher_view(ctx).as_ref(ctx).snapshot()
    }
}

impl PaneContent for AgentLauncherPane {
    fn id(&self) -> PaneId {
        PaneId::from_agent_launcher_pane_view(&self.view)
    }

    fn attach(
        &self,
        _group: &PaneGroup,
        focus_handle: crate::pane_group::focus_state::PaneFocusHandle,
        ctx: &mut ViewContext<PaneGroup>,
    ) {
        self.view
            .update(ctx, |view, ctx| view.set_focus_handle(focus_handle, ctx));

        let launcher_view = self.launcher_view(ctx);
        let pane_id = self.id();
        ctx.subscribe_to_view(
            &launcher_view,
            move |pane_group, _, event, ctx| match event {
                AgentLauncherViewEvent::Pane(pane_event) => {
                    pane_group.handle_pane_event(pane_id, pane_event, ctx)
                }
                AgentLauncherViewEvent::Start {
                    cwd,
                    command,
                    companions,
                } => pane_group.replace_agent_launcher_with_terminal(
                    pane_id,
                    cwd.clone(),
                    command.clone(),
                    companions.clone(),
                    ctx,
                ),
            },
        );
        ctx.subscribe_to_view(&self.view, move |group, _, event, ctx| {
            group.handle_pane_view_event(pane_id, event, ctx);
        });
    }

    fn detach(
        &self,
        _group: &PaneGroup,
        _detach_type: DetachType,
        ctx: &mut ViewContext<PaneGroup>,
    ) {
        let launcher_view = self.launcher_view(ctx);
        ctx.unsubscribe_to_view(&launcher_view);
        ctx.unsubscribe_to_view(&self.view);
    }

    fn snapshot(&self, app: &AppContext) -> LeafContents {
        LeafContents::AgentLauncher(self.launcher_snapshot(app))
    }

    fn has_application_focus(&self, ctx: &mut ViewContext<PaneGroup>) -> bool {
        self.view.is_self_or_child_focused(ctx)
    }

    fn focus(&self, ctx: &mut ViewContext<PaneGroup>) {
        self.launcher_view(ctx)
            .update(ctx, |view, ctx| view.focus(ctx));
    }

    fn shareable_link(
        &self,
        _ctx: &mut ViewContext<PaneGroup>,
    ) -> Result<ShareableLink, ShareableLinkError> {
        Ok(ShareableLink::Base)
    }

    fn pane_configuration(&self) -> ModelHandle<PaneConfiguration> {
        self.pane_configuration.clone()
    }

    fn is_pane_being_dragged(&self, ctx: &AppContext) -> bool {
        self.view.as_ref(ctx).is_being_dragged()
    }
}
