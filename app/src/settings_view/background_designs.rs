//! The background designs of the Appearance page: pick any image, crop it, and keep it as a design
//! to show behind Brasa.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use brasa_core::ui::theme::Fill as ThemeFill;
use brasa_core::ui::theme::color::internal_colors;
use brasa_errors::report_if_error;
use brasaui::assets::asset_cache::AssetSource;
use brasaui::color::ColorU;
use brasaui::elements::{
    Align, Border, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Fill, Flex,
    Hoverable, Image, MouseStateHandle, ParentElement, Point, Radius, Shrinkable, Text, Wrap,
};
use brasaui::event::{DispatchedEvent, Event};
use brasaui::geometry::rect::RectF;
use brasaui::geometry::vector::{Vector2F, vec2f};
use brasaui::image_cache::CacheOption;
use brasaui::platform::{Cursor, FilePickerConfiguration, FileType};
use brasaui::ui_components::button::ButtonVariant;
use brasaui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use brasaui::ui_components::slider::SliderStateHandle;
use brasaui::{
    AfterLayoutContext, AppContext, ClipBounds, Element, Entity, EventContext, LayoutContext,
    PaintContext, SingletonEntity, SizeConstraint, TypedActionView, View, ViewContext,
};
use settings::Setting as _;

use crate::appearance::Appearance;
use crate::settings::{BackgroundDesignSettings, ThemeSettings, background_designs_dir};
use crate::ui_components::blended_colors;
use crate::ui_components::buttons::icon_button_with_color;
use crate::ui_components::icons::Icon;

const TILE_WIDTH: f32 = 136.;
const TILE_HEIGHT: f32 = 84.;
const TILE_RADIUS: f32 = 10.;
const TILE_BORDER: f32 = 2.;
const CROP_AREA_MAX_HEIGHT: f32 = 300.;
/// The width the crop area takes when nothing bounds it.
const CROP_AREA_FALLBACK_WIDTH: f32 = 560.;
const STRENGTH_SLIDER_WIDTH: f32 = 240.;
/// The smallest a frame gets, as a share of the biggest one.
const MIN_FRAME_SHARE: f32 = 0.1;
const FRAME_SIZE_SLIDER_WIDTH: f32 = 240.;
/// The widest a stored image gets, which covers a 4K screen.
const MAX_STORED_WIDTH: u32 = 3840;
const JPEG_QUALITY: u8 = 90;
const SHADE: ColorU = ColorU {
    r: 0,
    g: 0,
    b: 0,
    a: 150,
};
/// The shape of the frame when the window's size isn't known.
const FALLBACK_ASPECT: f32 = 16. / 10.;

#[derive(Debug, Clone, PartialEq)]
pub enum BackgroundDesignsAction {
    ChooseImage,
    Edit(PathBuf),
    Save,
    Cancel,
    /// Shows the design at the index, or none.
    Activate(Option<usize>),
    Delete(usize),
    SetStrength(f32),
    /// Resizes the draft's frame to a percentage of the biggest it can be.
    SetFrameSize(f32),
}

/// An image being cropped into a new design.
struct Draft {
    source: PathBuf,
    image_size: Vector2F,
    /// Unset for GIFs, which keep their animation and so are used whole.
    frame: Option<FrameHandle>,
}

/// The part of the image a draft keeps, shared with the element that lets the user move it.
#[derive(Clone)]
struct FrameHandle(Rc<RefCell<FrameState>>);

struct FrameState {
    /// In the image's pixels.
    rect: RectF,
    /// The biggest the frame can be.
    largest: RectF,
    drag: Option<Drag>,
    is_hovered: bool,
}

struct Drag {
    from: Vector2F,
    rect_origin: Vector2F,
}

#[derive(Default)]
struct TileState {
    tile: MouseStateHandle,
    delete: MouseStateHandle,
}

pub struct BackgroundDesignsView {
    draft: Option<Draft>,
    is_saving: bool,
    error: Option<&'static str>,
    tiles: Vec<TileState>,
    no_image_tile: MouseStateHandle,
    new_tile: MouseStateHandle,
    save_button: MouseStateHandle,
    cancel_button: MouseStateHandle,
    strength_slider: SliderStateHandle,
    frame_size_slider: SliderStateHandle,
}

impl BackgroundDesignsView {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        ctx.subscribe_to_model(&BackgroundDesignSettings::handle(ctx), |me, _, _, ctx| {
            me.sync_tiles(ctx);
            ctx.notify();
        });
        let mut view = Self {
            draft: None,
            is_saving: false,
            error: None,
            tiles: Vec::new(),
            no_image_tile: Default::default(),
            new_tile: Default::default(),
            save_button: Default::default(),
            cancel_button: Default::default(),
            strength_slider: Default::default(),
            frame_size_slider: Default::default(),
        };
        view.sync_tiles(ctx);
        view
    }

    fn sync_tiles(&mut self, app: &AppContext) {
        let count = BackgroundDesignSettings::as_ref(app).designs.value().len();
        self.tiles.resize_with(count, Default::default);
    }

    fn choose_image(&mut self, ctx: &mut ViewContext<Self>) {
        let window_id = ctx.window_id();
        let view_id = ctx.view_id();
        ctx.open_file_picker(
            move |result, ctx| {
                if let Ok(paths) = result
                    && let Some(path) = paths.into_iter().next()
                {
                    ctx.dispatch_typed_action_for_view(
                        window_id,
                        view_id,
                        &BackgroundDesignsAction::Edit(PathBuf::from(path)),
                    );
                }
            },
            FilePickerConfiguration::new().set_allowed_file_types(vec![FileType::Image]),
        );
    }

    fn edit(&mut self, source: PathBuf, ctx: &mut ViewContext<Self>) {
        let image_size = match image::image_dimensions(&source) {
            Ok((width, height)) if width > 0 && height > 0 => vec2f(width as f32, height as f32),
            Ok(_) | Err(_) => {
                self.error = Some("Brasa can't read that image.");
                ctx.notify();
                return;
            }
        };
        let aspect = ctx
            .windows()
            .platform_window(ctx.window_id())
            .map(|window| window.as_ctx().size())
            .filter(|size| size.x() > 0. && size.y() > 0.)
            .map_or(FALLBACK_ASPECT, |size| size.x() / size.y());
        let frame = (!is_animated(&source)).then(|| {
            let largest = largest_frame(image_size, aspect);
            FrameHandle(Rc::new(RefCell::new(FrameState {
                rect: largest,
                largest,
                drag: None,
                is_hovered: false,
            })))
        });
        self.draft = Some(Draft {
            source,
            image_size,
            frame,
        });
        self.error = None;
        ctx.notify();
    }

    fn save(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(draft) = &self.draft else {
            return;
        };
        if self.is_saving {
            return;
        }
        let source = draft.source.clone();
        let crop = draft
            .frame
            .as_ref()
            .map(|frame| pixel_crop(frame.0.borrow().rect, draft.image_size));
        self.is_saving = true;
        ctx.notify();
        ctx.spawn(
            async move {
                tokio::task::spawn_blocking(move || {
                    store_image(&source, crop, &background_designs_dir())
                })
                .await
                .map_err(anyhow::Error::from)
                .and_then(|stored| stored)
            },
            |me, stored, ctx| {
                me.is_saving = false;
                match stored {
                    Ok(image) => {
                        me.draft = None;
                        me.error = None;
                        let theme = ThemeSettings::as_ref(ctx).theme_kind.value().clone();
                        BackgroundDesignSettings::handle(ctx).update(ctx, |designs, ctx| {
                            designs.add(image, theme, ctx);
                        });
                    }
                    Err(err) => {
                        log::warn!("Couldn't keep a background image: {err:#}");
                        me.error = Some("Brasa couldn't save that image.");
                    }
                }
                ctx.notify();
            },
        );
    }

    fn activate(&mut self, index: Option<usize>, ctx: &mut ViewContext<Self>) {
        // The design shows before its theme is set, so the theme is remembered for it rather
        // than for the design that showed before.
        let theme = BackgroundDesignSettings::handle(ctx).update(ctx, |designs, ctx| {
            designs.activate(index, ctx);
            designs
                .active()
                .and_then(|(_, design)| design.theme.clone())
        });
        if let Some(theme) = theme {
            ThemeSettings::handle(ctx).update(ctx, |settings, ctx| {
                if *settings.theme_kind.value() != theme {
                    report_if_error!(settings.theme_kind.set_value(theme, ctx));
                }
            });
        }
    }

    fn delete(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        let removed = BackgroundDesignSettings::handle(ctx)
            .update(ctx, |designs, ctx| designs.remove(index, ctx));
        if let Some(design) = removed
            && design.image.starts_with(background_designs_dir())
            && let Err(err) = std::fs::remove_file(&design.image)
        {
            log::warn!("Couldn't delete a background image: {err}");
        }
    }

    fn render_designs(&self, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
        let settings = BackgroundDesignSettings::as_ref(app);
        let active = settings.active();
        let active_index = active.map(|(index, _)| index);

        let mut tiles = Wrap::row().with_spacing(14.).with_run_spacing(14.);
        tiles.add_child(render_tile(
            &self.no_image_tile,
            render_tile_label("", None, appearance),
            active_index.is_none(),
            BackgroundDesignsAction::Activate(None),
            appearance,
            |_| render_tile_text("No image", None, appearance),
        ));
        for (index, (design, state)) in settings.designs.value().iter().zip(&self.tiles).enumerate()
        {
            let source = AssetSource::LocalFile {
                path: design.image.to_string_lossy().into_owned(),
                content_version: None,
            };
            let delete = self.render_delete_button(index, &state.delete, appearance);
            tiles.add_child(render_tile(
                &state.tile,
                render_tile_label(&design.name, Some(delete), appearance),
                active_index == Some(index),
                BackgroundDesignsAction::Activate(Some(index)),
                appearance,
                |_| {
                    Image::new(source, CacheOption::BySize)
                        .cover()
                        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(
                            TILE_RADIUS - TILE_BORDER,
                        )))
                        .finish()
                },
            ));
        }
        tiles.add_child(render_tile(
            &self.new_tile,
            render_tile_label("", None, appearance),
            false,
            BackgroundDesignsAction::ChooseImage,
            appearance,
            |_| render_tile_text("New design", Some(Icon::Plus), appearance),
        ));

        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_child(render_hint(
                "Pick any image, crop it and keep it as a design. Click a design to show it \
                 behind Brasa with the theme it was made with.",
                appearance,
            ))
            .with_child(tiles.finish());
        if let Some((_, design)) = active {
            column.add_child(self.render_strength(design.strength, appearance));
        }
        column.finish()
    }

    fn render_delete_button(
        &self,
        index: usize,
        mouse_state: &MouseStateHandle,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let ui_builder = appearance.ui_builder().clone();
        icon_button_with_color(
            appearance,
            Icon::Trash,
            false,
            mouse_state.clone(),
            blended_colors::text_sub(theme, theme.background()).into(),
        )
        .with_tooltip(move || ui_builder.tool_tip("Delete".to_string()).build().finish())
        .build()
        .on_click(move |ctx, _, _| {
            ctx.dispatch_typed_action(BackgroundDesignsAction::Delete(index));
        })
        .finish()
    }

    fn render_strength(&self, strength: u8, appearance: &Appearance) -> Box<dyn Element> {
        let slider = appearance
            .ui_builder()
            .slider(self.strength_slider.clone())
            .with_range(0.0..100.0)
            .with_default_value(strength as f32)
            .with_style(UiComponentStyles {
                width: Some(STRENGTH_SLIDER_WIDTH),
                margin: Some(Coords::default().top(3.).bottom(3.)),
                ..Default::default()
            })
            .on_change(|ctx, _, value| {
                ctx.dispatch_typed_action(BackgroundDesignsAction::SetStrength(value));
            })
            .build()
            .finish();
        Container::new(
            Flex::column()
                .with_cross_axis_alignment(CrossAxisAlignment::Start)
                .with_child(
                    Text::new(
                        format!("Image strength: {strength}"),
                        appearance.ui_font_family(),
                        appearance.ui_font_size(),
                    )
                    .with_color(appearance.theme().active_ui_text_color().into_solid())
                    .finish(),
                )
                .with_child(slider)
                .finish(),
        )
        .with_margin_top(18.)
        .finish()
    }

    fn render_draft(&self, draft: &Draft, appearance: &Appearance) -> Box<dyn Element> {
        let hint = if draft.frame.is_some() {
            "Drag the frame to choose what shows, and make it bigger or smaller with Size."
        } else {
            "GIFs keep moving, so the whole image is used."
        };
        let image = Image::new(
            AssetSource::LocalFile {
                path: draft.source.to_string_lossy().into_owned(),
                content_version: None,
            },
            CacheOption::Original,
        )
        .contain()
        .finish();
        let save_label = if self.is_saving {
            "Saving…"
        } else {
            "Save design"
        };
        let buttons = Flex::row()
            .with_child(
                appearance
                    .ui_builder()
                    .button(ButtonVariant::Secondary, self.cancel_button.clone())
                    .with_text_label("Cancel".to_string())
                    .build()
                    .on_click(|ctx, _, _| {
                        ctx.dispatch_typed_action(BackgroundDesignsAction::Cancel);
                    })
                    .finish(),
            )
            .with_child(
                Container::new(
                    appearance
                        .ui_builder()
                        .button(ButtonVariant::Accent, self.save_button.clone())
                        .with_text_label(save_label.to_string())
                        .build()
                        .on_click(|ctx, _, _| {
                            ctx.dispatch_typed_action(BackgroundDesignsAction::Save);
                        })
                        .finish(),
                )
                .with_margin_left(8.)
                .finish(),
            )
            .finish();
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_child(render_hint(hint, appearance))
            .with_child(
                CropArea {
                    image,
                    image_size: draft.image_size,
                    frame: draft.frame.clone(),
                    scale: 1.,
                    size: None,
                    origin: None,
                }
                .finish(),
            );
        if let Some(frame) = &draft.frame {
            column.add_child(self.render_frame_size(frame, appearance));
        }
        column
            .with_child(Container::new(buttons).with_margin_top(14.).finish())
            .finish()
    }

    fn render_frame_size(&self, frame: &FrameHandle, appearance: &Appearance) -> Box<dyn Element> {
        let share = {
            let state = frame.0.borrow();
            state.rect.width() / state.largest.width()
        };
        let slider = appearance
            .ui_builder()
            .slider(self.frame_size_slider.clone())
            .with_range(MIN_FRAME_SHARE * 100.0..100.0)
            .with_default_value(share * 100.)
            .with_style(UiComponentStyles {
                width: Some(FRAME_SIZE_SLIDER_WIDTH),
                margin: Some(Coords::default().top(3.).bottom(3.)),
                ..Default::default()
            })
            .on_drag(|ctx, _, value| {
                ctx.dispatch_typed_action(BackgroundDesignsAction::SetFrameSize(value));
            })
            .on_change(|ctx, _, value| {
                ctx.dispatch_typed_action(BackgroundDesignsAction::SetFrameSize(value));
            })
            .build()
            .finish();
        Container::new(
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(
                    Container::new(
                        Text::new_inline(
                            "Size",
                            appearance.ui_font_family(),
                            appearance.ui_font_size(),
                        )
                        .with_color(appearance.theme().active_ui_text_color().into_solid())
                        .finish(),
                    )
                    .with_margin_right(12.)
                    .finish(),
                )
                .with_child(slider)
                .finish(),
        )
        .with_margin_top(12.)
        .finish()
    }
}

fn render_hint(text: &'static str, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    Container::new(
        Text::new(text, appearance.ui_font_family(), appearance.ui_font_size())
            .with_color(blended_colors::text_sub(theme, theme.background()))
            .finish(),
    )
    .with_margin_bottom(12.)
    .finish()
}

fn render_tile(
    mouse_state: &MouseStateHandle,
    label: Box<dyn Element>,
    is_active: bool,
    action: BackgroundDesignsAction,
    appearance: &Appearance,
    render_content: impl FnOnce(&Appearance) -> Box<dyn Element>,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let content = render_content(appearance);
    let tile = Hoverable::new(mouse_state.clone(), |mouse| {
        let border = if is_active {
            theme.accent()
        } else if mouse.is_hovered() {
            ThemeFill::Solid(blended_colors::text_sub(theme, theme.background()))
        } else {
            theme.outline()
        };
        Container::new(
            ConstrainedBox::new(content)
                .with_width(TILE_WIDTH)
                .with_height(TILE_HEIGHT)
                .finish(),
        )
        .with_border(Border::all(TILE_BORDER).with_border_fill(border))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(TILE_RADIUS)))
        .finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
    .finish();
    Flex::column()
        .with_cross_axis_alignment(CrossAxisAlignment::Start)
        .with_child(tile)
        .with_child(label)
        .finish()
}

fn render_tile_label(
    name: &str,
    trailing: Option<Box<dyn Element>>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let mut row = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_child(
            Shrinkable::new(
                1.,
                Text::new_inline(
                    name.to_string(),
                    appearance.ui_font_family(),
                    appearance.ui_font_size(),
                )
                .with_color(appearance.theme().active_ui_text_color().into_solid())
                .finish(),
            )
            .finish(),
        );
    if let Some(trailing) = trailing {
        row.add_child(trailing);
    }
    ConstrainedBox::new(Container::new(row.finish()).with_margin_top(6.).finish())
        .with_width(TILE_WIDTH)
        .with_min_height(28.)
        .finish()
}

fn render_tile_text(text: &str, icon: Option<Icon>, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let color = blended_colors::text_sub(theme, theme.background());
    let mut column = Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Center);
    if let Some(icon) = icon {
        column.add_child(
            Container::new(
                ConstrainedBox::new(icon.to_brasaui_icon(ThemeFill::Solid(color)).finish())
                    .with_width(18.)
                    .with_height(18.)
                    .finish(),
            )
            .with_margin_bottom(6.)
            .finish(),
        );
    }
    column.add_child(
        Text::new_inline(
            text.to_string(),
            appearance.ui_font_family(),
            appearance.ui_font_size(),
        )
        .with_color(color)
        .finish(),
    );
    Container::new(Align::new(column.finish()).finish())
        .with_background(internal_colors::fg_overlay_1(theme))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(
            TILE_RADIUS - TILE_BORDER,
        )))
        .finish()
}

fn is_animated(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("gif"))
}

/// The biggest frame shaped `aspect` (width over height) that fits in an image of `image_size`,
/// centred on it.
fn largest_frame(image_size: Vector2F, aspect: f32) -> RectF {
    let size = if image_size.x() / image_size.y() > aspect {
        vec2f(image_size.y() * aspect, image_size.y())
    } else {
        vec2f(image_size.x(), image_size.x() / aspect)
    };
    RectF::new((image_size - size) * 0.5, size)
}

/// `frame` moved the least so that it lies inside an image of `image_size`.
fn kept_inside(frame: RectF, image_size: Vector2F) -> RectF {
    let max_x = (image_size.x() - frame.width()).max(0.);
    let max_y = (image_size.y() - frame.height()).max(0.);
    RectF::new(
        vec2f(
            frame.origin_x().clamp(0., max_x),
            frame.origin_y().clamp(0., max_y),
        ),
        frame.size(),
    )
}

/// `frame` resized around its centre to `share` of `largest`, staying between a tenth of it and all
/// of it, and inside the image.
fn resized(frame: RectF, share: f32, largest: RectF) -> RectF {
    let width = (largest.width() * share).clamp(largest.width() * MIN_FRAME_SHARE, largest.width());
    let size = frame.size() * (width / frame.width());
    let image_size = largest.size() + largest.origin() * 2.;
    kept_inside(RectF::new(frame.center() - size * 0.5, size), image_size)
}

/// `frame` in whole pixels of an image of `image_size`: x, y, width and height.
fn pixel_crop(frame: RectF, image_size: Vector2F) -> [u32; 4] {
    let image_width = image_size.x() as u32;
    let image_height = image_size.y() as u32;
    let x = (frame.origin_x().round().max(0.) as u32).min(image_width.saturating_sub(1));
    let y = (frame.origin_y().round().max(0.) as u32).min(image_height.saturating_sub(1));
    let width = (frame.width().round() as u32).clamp(1, image_width - x);
    let height = (frame.height().round() as u32).clamp(1, image_height - y);
    [x, y, width, height]
}

/// Keeps the image at `source` in `dir`, cropped to `crop` (x, y, width and height in pixels) when
/// given, else as it is. Returns where it was kept.
fn store_image(source: &Path, crop: Option<[u32; 4]>, dir: &Path) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let stem = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    let Some([x, y, width, height]) = crop else {
        let extension = source
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("img");
        let target = dir.join(format!("{stem}.{extension}"));
        std::fs::copy(source, &target)?;
        return Ok(target);
    };
    let mut image = image::ImageReader::open(source)?
        .with_guessed_format()?
        .decode()?
        .crop_imm(x, y, width, height);
    if image.width() > MAX_STORED_WIDTH {
        image = image.resize(
            MAX_STORED_WIDTH,
            u32::MAX,
            image::imageops::FilterType::Triangle,
        );
    }
    if image.color().has_alpha() {
        let target = dir.join(format!("{stem}.png"));
        image.save_with_format(&target, image::ImageFormat::Png)?;
        return Ok(target);
    }
    let target = dir.join(format!("{stem}.jpg"));
    let file = std::io::BufWriter::new(std::fs::File::create(&target)?);
    image::codecs::jpeg::JpegEncoder::new_with_quality(file, JPEG_QUALITY)
        .encode_image(&image.into_rgb8())?;
    Ok(target)
}

impl Entity for BackgroundDesignsView {
    type Event = ();
}

impl View for BackgroundDesignsView {
    fn ui_name() -> &'static str {
        "BackgroundDesignsView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let body = match &self.draft {
            Some(draft) => self.render_draft(draft, appearance),
            None => self.render_designs(appearance, app),
        };
        let mut column = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_child(body);
        if let Some(error) = self.error {
            column.add_child(
                Container::new(
                    Text::new(
                        error,
                        appearance.ui_font_family(),
                        appearance.ui_font_size(),
                    )
                    .with_color(appearance.theme().ui_error_color())
                    .finish(),
                )
                .with_margin_top(10.)
                .finish(),
            );
        }
        Container::new(column.finish())
            .with_padding_bottom(12.)
            .finish()
    }
}

impl TypedActionView for BackgroundDesignsView {
    type Action = BackgroundDesignsAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            BackgroundDesignsAction::ChooseImage => self.choose_image(ctx),
            BackgroundDesignsAction::Edit(path) => self.edit(path.clone(), ctx),
            BackgroundDesignsAction::Save => self.save(ctx),
            // A design being saved is kept once saved, so it can't be cancelled any more.
            BackgroundDesignsAction::Cancel if self.is_saving => {}
            BackgroundDesignsAction::Cancel => {
                self.draft = None;
                self.error = None;
                ctx.notify();
            }
            BackgroundDesignsAction::Activate(index) => self.activate(*index, ctx),
            BackgroundDesignsAction::Delete(index) => self.delete(*index, ctx),
            BackgroundDesignsAction::SetFrameSize(percent) => {
                if let Some(frame) = self.draft.as_ref().and_then(|draft| draft.frame.as_ref()) {
                    let mut state = frame.0.borrow_mut();
                    state.rect = resized(state.rect, percent / 100., state.largest);
                }
                ctx.notify();
            }
            BackgroundDesignsAction::SetStrength(value) => {
                let strength = value.round().clamp(0., 100.) as u8;
                BackgroundDesignSettings::handle(ctx).update(ctx, |designs, ctx| {
                    designs.set_active_strength(strength, ctx);
                });
            }
        }
    }
}

/// The image of a draft, with a frame over it the user drags to choose what to keep.
struct CropArea {
    image: Box<dyn Element>,
    image_size: Vector2F,
    frame: Option<FrameHandle>,
    /// Screen pixels per image pixel.
    scale: f32,
    size: Option<Vector2F>,
    origin: Option<Point>,
}

impl CropArea {
    fn frame_on_screen(&self, frame: RectF, origin: Vector2F) -> RectF {
        RectF::new(
            origin + frame.origin() * self.scale,
            frame.size() * self.scale,
        )
    }
}

impl Element for CropArea {
    fn layout(
        &mut self,
        constraint: SizeConstraint,
        ctx: &mut LayoutContext,
        app: &AppContext,
    ) -> Vector2F {
        let max_width = if constraint.max.x().is_finite() {
            constraint.max.x()
        } else {
            CROP_AREA_FALLBACK_WIDTH
        };
        self.scale =
            (max_width / self.image_size.x()).min(CROP_AREA_MAX_HEIGHT / self.image_size.y());
        let size = self.image_size * self.scale;
        self.image.layout(SizeConstraint::strict(size), ctx, app);
        self.size = Some(size);
        size
    }

    fn after_layout(&mut self, ctx: &mut AfterLayoutContext, app: &AppContext) {
        self.image.after_layout(ctx, app);
    }

    fn paint(&mut self, origin: Vector2F, ctx: &mut PaintContext, app: &AppContext) {
        self.origin = Some(Point::from_vec2f(origin, ctx.scene.z_index()));
        self.image.paint(origin, ctx, app);
        let (Some(frame), Some(size)) = (&self.frame, self.size) else {
            return;
        };
        let bounds = RectF::new(origin, size);
        let frame = self.frame_on_screen(frame.0.borrow().rect, origin);
        ctx.scene.start_layer(ClipBounds::ActiveLayer);
        for shade in shades_around(bounds, frame) {
            if shade.width() > 0. && shade.height() > 0. {
                ctx.scene
                    .draw_rect_without_hit_recording(shade)
                    .with_background(Fill::Solid(SHADE));
            }
        }
        ctx.scene
            .draw_rect_without_hit_recording(frame)
            .with_border(Border::all(2.).with_border_color(ColorU::white()));
        ctx.scene.stop_layer();
    }

    fn dispatch_event(
        &mut self,
        event: &DispatchedEvent,
        ctx: &mut EventContext,
        _: &AppContext,
    ) -> bool {
        let (Some(frame), Some(origin), Some(size)) = (&self.frame, self.origin, self.size) else {
            return false;
        };
        let bounds = RectF::new(origin.xy(), size);
        let mut state = frame.0.borrow_mut();
        match event.raw_event() {
            Event::LeftMouseDown { position, .. } if bounds.contains_point(*position) => {
                let at = (*position - origin.xy()) * (1. / self.scale);
                if !state.rect.contains_point(at) {
                    let size = state.rect.size();
                    state.rect = kept_inside(RectF::new(at - size * 0.5, size), self.image_size);
                }
                state.drag = Some(Drag {
                    from: *position,
                    rect_origin: state.rect.origin(),
                });
                ctx.set_cursor(Cursor::ClosedHand, origin.z_index());
                ctx.notify();
                true
            }
            Event::LeftMouseDown { .. } => {
                // A press elsewhere means the last drag is over, even when its release was missed.
                state.drag = None;
                false
            }
            Event::LeftMouseDragged { position, .. } => {
                let Some(drag) = &state.drag else {
                    return false;
                };
                let moved = (*position - drag.from) * (1. / self.scale);
                let size = state.rect.size();
                state.rect =
                    kept_inside(RectF::new(drag.rect_origin + moved, size), self.image_size);
                ctx.notify();
                true
            }
            Event::LeftMouseUp { .. } => {
                if state.drag.take().is_none() {
                    return false;
                }
                ctx.reset_cursor();
                true
            }
            Event::MouseMoved { position, .. } => {
                let is_over = bounds.contains_point(*position);
                if is_over {
                    ctx.set_cursor(Cursor::OpenHand, origin.z_index());
                } else if state.is_hovered {
                    ctx.reset_cursor();
                }
                state.is_hovered = is_over;
                false
            }
            _ => false,
        }
    }

    fn size(&self) -> Option<Vector2F> {
        self.size
    }

    fn origin(&self) -> Option<Point> {
        self.origin
    }
}

/// The parts of `bounds` around `frame`: above, below, left and right of it.
fn shades_around(bounds: RectF, frame: RectF) -> [RectF; 4] {
    [
        RectF::from_points(bounds.origin(), vec2f(bounds.max_x(), frame.min_y())),
        RectF::from_points(vec2f(bounds.min_x(), frame.max_y()), bounds.lower_right()),
        RectF::from_points(
            vec2f(bounds.min_x(), frame.min_y()),
            vec2f(frame.min_x(), frame.max_y()),
        ),
        RectF::from_points(
            vec2f(frame.max_x(), frame.min_y()),
            vec2f(bounds.max_x(), frame.max_y()),
        ),
    ]
}

#[cfg(test)]
#[path = "background_designs_tests.rs"]
mod tests;
