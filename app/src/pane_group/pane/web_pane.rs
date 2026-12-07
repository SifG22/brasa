use brasaui::{AppContext, ModelHandle, View, ViewContext, ViewHandle};

use super::view::PaneView;
use super::{
    DetachType, PaneConfiguration, PaneContent, PaneGroup, PaneId, ShareableLink,
    ShareableLinkError,
};
use crate::app_state::LeafContents;
use crate::dev_preview::{WebPaneEvent, WebPaneView};

pub struct WebPane {
    view: ViewHandle<PaneView<WebPaneView>>,
    pane_configuration: ModelHandle<PaneConfiguration>,
}

impl WebPane {
    /// A pane showing the page at `url`.
    pub fn new<V: View>(url: String, ctx: &mut ViewContext<V>) -> Self {
        let web_view = ctx.add_typed_action_view(|ctx| WebPaneView::new(url, ctx));
        let pane_configuration = web_view.as_ref(ctx).pane_configuration();
        let view = ctx.add_typed_action_view(|ctx| {
            let pane_id = PaneId::from_web_pane_ctx(ctx);
            PaneView::new(pane_id, web_view, (), pane_configuration.clone(), ctx)
        });
        Self {
            view,
            pane_configuration,
        }
    }

    fn web_view(&self, ctx: &AppContext) -> ViewHandle<WebPaneView> {
        self.view.as_ref(ctx).child(ctx)
    }

    pub fn url(&self, ctx: &AppContext) -> String {
        self.web_view(ctx).as_ref(ctx).url().to_string()
    }

    pub fn reload(&self, ctx: &AppContext) {
        self.web_view(ctx).as_ref(ctx).reload();
    }
}

impl PaneContent for WebPane {
    fn id(&self) -> PaneId {
        PaneId::from_web_pane_view(&self.view)
    }

    fn attach(
        &self,
        _group: &PaneGroup,
        focus_handle: crate::pane_group::focus_state::PaneFocusHandle,
        ctx: &mut ViewContext<PaneGroup>,
    ) {
        self.view
            .update(ctx, |view, ctx| view.set_focus_handle(focus_handle, ctx));

        let web_view = self.web_view(ctx);
        let pane_id = self.id();
        ctx.subscribe_to_view(&web_view, move |pane_group, _, event, ctx| match event {
            WebPaneEvent::Pane(pane_event) => {
                pane_group.handle_pane_event(pane_id, pane_event, ctx)
            }
        });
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
        let web_view = self.web_view(ctx);
        ctx.unsubscribe_to_view(&web_view);
        ctx.unsubscribe_to_view(&self.view);
    }

    fn snapshot(&self, app: &AppContext) -> LeafContents {
        LeafContents::WebPreview(self.web_view(app).as_ref(app).snapshot())
    }

    fn has_application_focus(&self, ctx: &mut ViewContext<PaneGroup>) -> bool {
        self.view.is_self_or_child_focused(ctx)
    }

    fn focus(&self, ctx: &mut ViewContext<PaneGroup>) {
        self.web_view(ctx).update(ctx, |view, ctx| view.focus(ctx));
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
