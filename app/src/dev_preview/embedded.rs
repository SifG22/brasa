//! Web pages shown inside panes. Each page is a native web view laid over the window where its pane
//! was drawn in the last frame, and hidden while its pane isn't drawn or something is drawn over
//! it, such as a menu, since a native view always covers what Brasa draws.

use std::sync::atomic::{AtomicUsize, Ordering};

use brasaui::color::ColorU;
use brasaui::elements::Point;
use brasaui::geometry::vector::Vector2F;
use brasaui::{AppContext, WindowId};

pub use imp::{
    close, current_url, focus, has_failed, is_supported, open, painted, release_focus, reload,
};

/// One page shown inside a pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EmbedId(usize);

impl EmbedId {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// Elements drawn over a page by less than this don't hide it, such as dividers' drag handles.
const MIN_COVERING_OVERLAP: f32 = 12.;

/// Lays the pages of `window_id` over where their panes were just drawn.
pub fn after_frame(window_id: WindowId, ctx: &AppContext) {
    let Some(presenter) = ctx.presenter(window_id) else {
        return;
    };
    let presenter = presenter.borrow();
    let Some(scale_factor) = presenter.scene().map(|scene| scene.scale_factor()) else {
        return;
    };
    imp::place(
        window_id,
        |origin, size| {
            let is_shown = size.x() >= 1.
                && size.y() >= 1.
                && !presenter.is_rect_covered(origin, size, MIN_COVERING_OVERLAP);
            is_shown.then(|| PhysicalRect {
                x: (origin.x() * scale_factor).round() as i32,
                y: (origin.y() * scale_factor).round() as i32,
                width: (size.x() * scale_factor).round() as u32,
                height: (size.y() * scale_factor).round() as u32,
            })
        },
        || ctx.windows().native_window_handle(window_id),
    );
}

/// Where a page goes in its window, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
struct PhysicalRect {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

#[cfg(windows)]
mod imp {
    use command::blocking::Command;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::num::NonZeroIsize;
    use std::rc::Rc;

    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
    use wry::dpi::{PhysicalPosition, PhysicalSize};
    use wry::raw_window_handle::{
        HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
    };
    use wry::{NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder};

    use super::{ColorU, EmbedId, PhysicalRect, Point, Vector2F, WindowId};

    struct Embed {
        window_id: WindowId,
        url: String,
        background: ColorU,
        webview: Option<Rc<WebView>>,
        /// The window its web view was put in.
        parent: Option<isize>,
        /// Set once making its web view failed, so it isn't tried on every frame.
        failed: bool,
        /// Where its pane was drawn in the frame being drawn, in that frame's coordinates.
        drawn_at: Option<(Point, Vector2F)>,
        bounds: Option<PhysicalRect>,
        is_visible: bool,
    }

    thread_local! {
        static EMBEDS: RefCell<HashMap<EmbedId, Embed>> = RefCell::new(HashMap::new());
        /// Shared by all pages, so that they share one browser profile.
        static WEB_CONTEXT: RefCell<Option<WebContext>> = const { RefCell::new(None) };
    }

    /// Whether pages can be shown inside panes, with the WebView2 runtime that comes with Windows.
    pub fn is_supported() -> bool {
        true
    }

    /// Whether the page of `id` couldn't be shown, such as when WebView2 was removed.
    pub fn has_failed(id: EmbedId) -> bool {
        EMBEDS.with_borrow(|embeds| embeds.get(&id).is_some_and(|embed| embed.failed))
    }

    /// Starts showing `url` in a pane of `window_id`, once the pane is drawn.
    pub fn open(id: EmbedId, window_id: WindowId, url: &str, background: ColorU) {
        EMBEDS.with_borrow_mut(|embeds| {
            embeds.insert(
                id,
                Embed {
                    window_id,
                    url: url.to_string(),
                    background,
                    webview: None,
                    parent: None,
                    failed: false,
                    drawn_at: None,
                    bounds: None,
                    is_visible: false,
                },
            );
        });
    }

    pub fn close(id: EmbedId) {
        // Dropped outside the borrow, since dropping a web view can run window messages.
        let embed = EMBEDS.with_borrow_mut(|embeds| embeds.remove(&id));
        drop(embed);
    }

    /// Records that the pane of `id` was drawn at `origin` with `size` in the frame being drawn.
    pub fn painted(id: EmbedId, origin: Point, size: Vector2F) {
        EMBEDS.with_borrow_mut(|embeds| {
            if let Some(embed) = embeds.get_mut(&id) {
                embed.drawn_at = Some((origin, size));
            }
        });
    }

    /// The page shown now, which is where the user browsed to.
    pub fn current_url(id: EmbedId) -> Option<String> {
        let (webview, url) = EMBEDS.with_borrow(|embeds| {
            let embed = embeds.get(&id)?;
            Some((embed.webview.clone(), embed.url.clone()))
        })?;
        Some(
            webview
                .and_then(|webview| webview.url().ok())
                .unwrap_or(url),
        )
    }

    pub fn reload(id: EmbedId) {
        if let Some(webview) = webview(id) {
            log_error("reload", webview.reload());
        }
    }

    /// Gives the keyboard to the page.
    pub fn focus(id: EmbedId) {
        if let Some(webview) = webview(id) {
            log_error("focus", webview.focus());
        }
    }

    /// Gives the keyboard back to Brasa if the page has it.
    pub fn release_focus(id: EmbedId) {
        let Some((webview, parent)) = EMBEDS.with_borrow(|embeds| {
            let embed = embeds.get(&id)?;
            Some((embed.webview.clone()?, embed.parent?))
        }) else {
            return;
        };
        // SAFETY: GetFocus only reads which window of this thread has the keyboard.
        let focused = unsafe { GetFocus() };
        if focused != HWND(parent as _) {
            log_error("release focus", webview.focus_parent());
        }
    }

    fn webview(id: EmbedId) -> Option<Rc<WebView>> {
        EMBEDS.with_borrow(|embeds| embeds.get(&id)?.webview.clone())
    }

    enum Step {
        Create {
            id: EmbedId,
            url: String,
            background: ColorU,
            bounds: PhysicalRect,
        },
        Move(Rc<WebView>, PhysicalRect),
        Show(Rc<WebView>, bool),
    }

    /// Lays the pages of `window_id` where `bounds_for` says their panes are, or hides them.
    pub(super) fn place(
        window_id: WindowId,
        bounds_for: impl Fn(Point, Vector2F) -> Option<PhysicalRect>,
        window_handle: impl FnOnce() -> Option<isize>,
    ) {
        // Worked out first and done after, since web views can run window messages while they
        // change.
        let steps = EMBEDS.with_borrow_mut(|embeds| {
            let mut steps = Vec::new();
            for (id, embed) in embeds
                .iter_mut()
                .filter(|(_, embed)| embed.window_id == window_id)
            {
                let bounds = embed
                    .drawn_at
                    .take()
                    .and_then(|(origin, size)| bounds_for(origin, size));
                match (bounds, &embed.webview) {
                    (Some(bounds), Some(webview)) => {
                        if embed.bounds != Some(bounds) {
                            embed.bounds = Some(bounds);
                            steps.push(Step::Move(webview.clone(), bounds));
                        }
                        if !embed.is_visible {
                            embed.is_visible = true;
                            steps.push(Step::Show(webview.clone(), true));
                        }
                    }
                    (Some(bounds), None) => {
                        if !embed.failed {
                            steps.push(Step::Create {
                                id: *id,
                                url: embed.url.clone(),
                                background: embed.background,
                                bounds,
                            });
                        }
                    }
                    (None, Some(webview)) => {
                        if embed.is_visible {
                            embed.is_visible = false;
                            steps.push(Step::Show(webview.clone(), false));
                        }
                    }
                    (None, None) => {}
                }
            }
            steps
        });
        if steps.is_empty() {
            return;
        }

        let mut parent = None;
        let mut window_handle = Some(window_handle);
        for step in steps {
            match step {
                Step::Create {
                    id,
                    url,
                    background,
                    bounds,
                } => {
                    if parent.is_none() {
                        parent = window_handle.take().and_then(|handle| handle());
                    }
                    let webview =
                        parent.and_then(|parent| create(parent, &url, background, bounds));
                    EMBEDS.with_borrow_mut(|embeds| match embeds.get_mut(&id) {
                        Some(embed) => match webview {
                            Some(webview) => {
                                embed.webview = Some(Rc::new(webview));
                                embed.parent = parent;
                                embed.bounds = Some(bounds);
                                embed.is_visible = true;
                            }
                            None => embed.failed = true,
                        },
                        // The pane closed while its web view was being made.
                        None => drop(webview),
                    });
                }
                Step::Move(webview, bounds) => {
                    log_error("move", webview.set_bounds(rect(bounds)));
                }
                Step::Show(webview, is_visible) => {
                    log_error("show", webview.set_visible(is_visible));
                }
            }
        }
    }

    fn create(
        parent: isize,
        url: &str,
        background: ColorU,
        bounds: PhysicalRect,
    ) -> Option<WebView> {
        let parent = ParentWindow(NonZeroIsize::new(parent)?);
        WEB_CONTEXT.with_borrow_mut(|context| {
            let context = context.get_or_insert_with(|| {
                WebContext::new(Some(brasa_core::paths::state_dir().join("web-preview")))
            });
            WebViewBuilder::new_with_web_context(context)
                .with_url(url)
                .with_bounds(rect(bounds))
                .with_background_color((background.r, background.g, background.b, 255))
                .with_focused(false)
                .with_new_window_req_handler(|url, _| {
                    open_in_browser(&url);
                    NewWindowResponse::Deny
                })
                .build_as_child(&parent)
                .inspect_err(|err| log::warn!("Couldn't show a page inside a pane: {err}"))
                .ok()
        })
    }

    /// Opens links that ask for a new window in the default browser, not over Brasa.
    fn open_in_browser(url: &str) {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return;
        }
        if let Err(err) = Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
        {
            log::warn!("Couldn't open {url} in the browser: {err}");
        }
    }

    fn rect(bounds: PhysicalRect) -> Rect {
        Rect {
            position: PhysicalPosition::new(bounds.x, bounds.y).into(),
            size: PhysicalSize::new(bounds.width, bounds.height).into(),
        }
    }

    fn log_error(what: &str, result: wry::Result<()>) {
        if let Err(err) = result {
            log::warn!("Couldn't {what} a page inside a pane: {err}");
        }
    }

    struct ParentWindow(NonZeroIsize);

    impl HasWindowHandle for ParentWindow {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let handle = RawWindowHandle::Win32(Win32WindowHandle::new(self.0));
            // SAFETY: Brasa's window outlives the web views placed in it, which close with their
            // panes.
            Ok(unsafe { WindowHandle::borrow_raw(handle) })
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{ColorU, EmbedId, PhysicalRect, Point, Vector2F, WindowId};

    pub fn is_supported() -> bool {
        false
    }

    pub fn has_failed(_id: EmbedId) -> bool {
        false
    }

    pub fn open(_id: EmbedId, _window_id: WindowId, _url: &str, _background: ColorU) {}

    pub fn close(_id: EmbedId) {}

    pub fn painted(_id: EmbedId, _origin: Point, _size: Vector2F) {}

    pub fn current_url(_id: EmbedId) -> Option<String> {
        None
    }

    pub fn reload(_id: EmbedId) {}

    pub fn focus(_id: EmbedId) {}

    pub fn release_focus(_id: EmbedId) {}

    pub(super) fn place(
        _window_id: WindowId,
        _bounds_for: impl Fn(Point, Vector2F) -> Option<PhysicalRect>,
        _window_handle: impl FnOnce() -> Option<isize>,
    ) {
    }
}
