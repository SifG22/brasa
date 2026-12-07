//! A pane that shows a web page, such as the page of a dev server.

use brasaui::elements::{
    Align, Container, Flex, MouseStateHandle, ParentElement, Point, Stack, Text,
};
use brasaui::event::{DispatchedEvent, Event};
use brasaui::geometry::vector::{Vector2F, vec2f};
use brasaui::text_layout::ClipConfig;
use brasaui::ui_components::components::UiComponent;
use brasaui::{
    AfterLayoutContext, AppContext, Element, Entity, EventContext, LayoutContext, ModelHandle,
    PaintContext, SingletonEntity, SizeConstraint, TypedActionView, View, ViewContext,
};

use super::embedded::{self, EmbedId};
use super::open_page;
use crate::app_state::WebPreviewPaneSnapshot;
use crate::appearance::Appearance;
use crate::pane_group::focus_state::PaneFocusHandle;
use crate::pane_group::pane::view::{self, HeaderContent, StandardHeader, StandardHeaderOptions};
use crate::pane_group::{BackingView, PaneConfiguration, PaneEvent, PaneHeaderAction};
use crate::ui_components::buttons::icon_button_with_color;
use crate::ui_components::{blended_colors, icons};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebPaneEvent {
    Pane(PaneEvent),
}

/// Actions of the pane header's overflow menu, which has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebPaneMenuAction {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebPaneAction {
    Reload,
    /// Moves the page to a window of its own.
    PopOut,
}

pub struct WebPaneView {
    embed: EmbedId,
    url: String,
    pane_configuration: ModelHandle<PaneConfiguration>,
    focus_handle: Option<PaneFocusHandle>,
    reload_button: MouseStateHandle,
    pop_out_button: MouseStateHandle,
}

impl WebPaneView {
    pub fn new(url: String, ctx: &mut ViewContext<Self>) -> Self {
        let title = title_of(&url);
        let pane_configuration = ctx.add_model(|_ctx| PaneConfiguration::new(title));
        let embed = EmbedId::new();
        let background = Appearance::as_ref(ctx).theme().background().into_solid();
        embedded::open(embed, ctx.window_id(), &url, background);
        Self {
            embed,
            url,
            pane_configuration,
            focus_handle: None,
            reload_button: Default::default(),
            pop_out_button: Default::default(),
        }
    }

    pub fn pane_configuration(&self) -> ModelHandle<PaneConfiguration> {
        self.pane_configuration.clone()
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn snapshot(&self) -> WebPreviewPaneSnapshot {
        WebPreviewPaneSnapshot {
            url: self.url.clone(),
        }
    }

    pub fn reload(&self) {
        embedded::reload(self.embed);
    }

    pub fn focus(&mut self, ctx: &mut ViewContext<Self>) {
        ctx.focus_self();
        embedded::focus(self.embed);
    }

    fn render_header_button(
        &self,
        icon: icons::Icon,
        tooltip: &'static str,
        mouse_state: &MouseStateHandle,
        action: WebPaneAction,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let ui_builder = appearance.ui_builder().clone();
        icon_button_with_color(
            appearance,
            icon,
            false,
            mouse_state.clone(),
            blended_colors::text_sub(theme, theme.background()).into(),
        )
        .with_tooltip(move || ui_builder.tool_tip(tooltip.to_string()).build().finish())
        .build()
        .on_click(move |ctx, _, _| {
            ctx.dispatch_typed_action::<PaneHeaderAction<WebPaneMenuAction, WebPaneAction>>(
                PaneHeaderAction::CustomAction(action.clone()),
            );
        })
        .finish()
    }
}

impl Drop for WebPaneView {
    fn drop(&mut self) {
        embedded::close(self.embed);
    }
}

/// What a pane showing `url` is called: its host and port, which tell dev servers apart.
fn title_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#'])
        .next()
        .filter(|host| !host.is_empty())
        .unwrap_or(url)
        .to_string()
}

impl Entity for WebPaneView {
    type Event = WebPaneEvent;
}

impl View for WebPaneView {
    fn ui_name() -> &'static str {
        "WebPaneView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let can_show = embedded::is_supported() && !embedded::has_failed(self.embed);
        let message = if can_show {
            format!("Loading {}…", title_of(&self.url))
        } else {
            "This computer can't show pages inside Brasa: open it in a window from this \
             pane's header"
                .to_string()
        };
        let behind = Align::new(
            Text::new(message, appearance.ui_font_family(), 13.)
                .with_color(blended_colors::text_sub(theme, theme.background()))
                .finish(),
        )
        .finish();
        let mut stack = Stack::new().with_child(
            Container::new(behind)
                .with_background(theme.background())
                .finish(),
        );
        if can_show {
            stack = stack.with_child(PageArea::new(self.embed).finish());
        }
        stack.finish()
    }
}

impl TypedActionView for WebPaneView {
    type Action = WebPaneAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            WebPaneAction::Reload => self.reload(),
            WebPaneAction::PopOut => {
                let url = embedded::current_url(self.embed).unwrap_or_else(|| self.url.clone());
                open_page(&url, ctx);
                ctx.emit(WebPaneEvent::Pane(PaneEvent::Close));
            }
        }
    }
}

impl BackingView for WebPaneView {
    type PaneHeaderOverflowMenuAction = WebPaneMenuAction;
    type CustomAction = WebPaneAction;
    type AssociatedData = ();

    fn handle_pane_header_overflow_menu_action(
        &mut self,
        action: &Self::PaneHeaderOverflowMenuAction,
        _ctx: &mut ViewContext<Self>,
    ) {
        match *action {}
    }

    fn handle_custom_action(&mut self, action: &Self::CustomAction, ctx: &mut ViewContext<Self>) {
        self.handle_action(action, ctx);
    }

    fn close(&mut self, ctx: &mut ViewContext<Self>) {
        ctx.emit(WebPaneEvent::Pane(PaneEvent::Close));
    }

    fn focus_contents(&mut self, ctx: &mut ViewContext<Self>) {
        self.focus(ctx);
    }

    fn render_header_content(
        &self,
        _ctx: &view::HeaderRenderContext<'_>,
        app: &AppContext,
    ) -> HeaderContent {
        let buttons = Flex::row()
            .with_child(self.render_header_button(
                icons::Icon::Refresh,
                "Reload",
                &self.reload_button,
                WebPaneAction::Reload,
                app,
            ))
            .with_child(self.render_header_button(
                icons::Icon::LinkExternal,
                "Open in a window",
                &self.pop_out_button,
                WebPaneAction::PopOut,
                app,
            ))
            .finish();
        HeaderContent::Standard(StandardHeader {
            title: title_of(&self.url),
            title_secondary: None,
            title_style: None,
            title_clip_config: ClipConfig::start(),
            title_max_width: None,
            left_of_title: None,
            right_of_title: None,
            left_of_overflow: Some(buttons),
            options: StandardHeaderOptions {
                always_show_icons: true,
                ..StandardHeaderOptions::default()
            },
        })
    }

    fn set_focus_handle(&mut self, focus_handle: PaneFocusHandle, _ctx: &mut ViewContext<Self>) {
        self.focus_handle = Some(focus_handle);
    }
}

/// The area the page is laid over, which tells it where it was drawn.
struct PageArea {
    embed: EmbedId,
    size: Option<Vector2F>,
    origin: Option<Point>,
}

impl PageArea {
    fn new(embed: EmbedId) -> Self {
        Self {
            embed,
            size: None,
            origin: None,
        }
    }
}

impl Element for PageArea {
    fn layout(
        &mut self,
        constraint: SizeConstraint,
        _: &mut LayoutContext,
        _: &AppContext,
    ) -> Vector2F {
        let size = vec2f(
            bounded_or(constraint.max.x(), constraint.min.x()),
            bounded_or(constraint.max.y(), constraint.min.y()),
        );
        self.size = Some(size);
        size
    }

    fn after_layout(&mut self, _: &mut AfterLayoutContext, _: &AppContext) {}

    fn paint(&mut self, origin: Vector2F, ctx: &mut PaintContext, _: &AppContext) {
        let origin = Point::from_vec2f(origin, ctx.scene.z_index());
        self.origin = Some(origin);
        if let Some(size) = self.size {
            embedded::painted(self.embed, origin, size);
        }
    }

    fn dispatch_event(
        &mut self,
        event: &DispatchedEvent,
        _: &mut EventContext,
        _: &AppContext,
    ) -> bool {
        // Clicks on the page itself go to the page, so these are clicks elsewhere in Brasa.
        if let Event::LeftMouseDown { .. } | Event::RightMouseDown { .. } = event.raw_event() {
            embedded::release_focus(self.embed);
        }
        false
    }

    fn size(&self) -> Option<Vector2F> {
        self.size
    }

    fn origin(&self) -> Option<Point> {
        self.origin
    }
}

fn bounded_or(max: f32, min: f32) -> f32 {
    if max.is_finite() { max } else { min }
}

#[cfg(test)]
#[path = "web_pane_tests.rs"]
mod tests;
