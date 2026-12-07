//! The "New session" page: asks what to build and starts the chosen agent with that prompt in a
//! terminal of the folder.

use std::collections::HashMap;
use std::path::PathBuf;

use brasa_core::ui::appearance::Appearance;
use brasa_core::ui::theme::Fill;
use brasa_core::ui::theme::color::internal_colors;
use brasa_editor::editor::NavigationKey;
use brasaui::elements::{
    Align, Border, ChildAnchor, ChildView, ConstrainedBox, Container, CornerRadius,
    CrossAxisAlignment, Empty, Expanded, Flex, Hoverable, MainAxisSize, MouseStateHandle,
    OffsetPositioning, ParentAnchor, ParentElement, ParentOffsetBounds, Radius, Shrinkable, Stack,
    Text,
};
use brasaui::platform::{Cursor, FilePickerConfiguration};
use brasaui::text_layout::ClipConfig;
use brasaui::ui_components::components::{UiComponent, UiComponentStyles};
use brasaui::ui_components::text_input::TextInput;
use brasaui::{
    AppContext, Element, Entity, FocusContext, ModelHandle, SingletonEntity, TypedActionView, View,
    ViewContext, ViewHandle,
};
use enum_iterator::all;
use pathfinder_color::ColorU;
use pathfinder_geometry::vector::vec2f;

use super::catalog::{LaunchAgent, display_path};
use super::model::AgentLauncherModel;
use crate::app_state::AgentLauncherPaneSnapshot;
use crate::editor::{
    EditorView, Event as EditorEvent, PropagateAndNoOpNavigationKeys, SingleLineEditorOptions,
    TextOptions,
};
use crate::menu::{Event as MenuEvent, Menu, MenuItem, MenuItemFields};
use crate::pane_group::focus_state::PaneFocusHandle;
use crate::pane_group::pane::view::{self, HeaderContent, StandardHeader, StandardHeaderOptions};
use crate::pane_group::{BackingView, PaneConfiguration, PaneEvent};
use crate::ui_components::icons::Icon;

const TITLE: &str = "New session";
const CONTENT_MAX_WIDTH: f32 = 860.;
const PROMPT_FONT_SIZE: f32 = 28.;
const AGENT_ICON_SIZE: f32 = 30.;
/// Space between the agent icon and the prompt, which the controls below the prompt line up with.
const PROMPT_INDENT: f32 = AGENT_ICON_SIZE + 16.;
const DETAIL_FONT_SIZE: f32 = 14.;
const DETAIL_ICON_SIZE: f32 = 16.;
const MENU_WIDTH: f32 = 260.;
const MENU_ICON_SIZE: f32 = 16.;
const CHIP_FONT_SIZE: f32 = 13.;
const CHIP_ICON_SIZE: f32 = 14.;

/// The dropdowns of the launcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LauncherMenu {
    Agent,
    Model,
    Effort,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AgentLauncherAction {
    OpenTerminal,
    ChooseFolder,
    SetFolder(PathBuf),
    ToggleMenu(LauncherMenu),
    Select(LaunchAgent),
    /// Adds the agent to the ones that run the prompt beside the selected one, or takes it out.
    ToggleCompanion(LaunchAgent),
    /// `None` goes back to the agent's default model.
    SelectModel(Option<String>),
    /// `None` goes back to the agent's default effort.
    SelectEffort(Option<String>),
    ToggleFullAccess,
    AttachFiles,
    InsertPaths(Vec<String>),
}

#[derive(Clone, Debug)]
pub enum AgentLauncherViewEvent {
    Pane(PaneEvent),
    /// Replace the page with a terminal in `cwd` that runs `command`, or just opens when there is
    /// none, and open a terminal beside it for each of `companions`.
    Start {
        cwd: Option<PathBuf>,
        command: Option<String>,
        companions: Vec<String>,
    },
}

pub struct AgentLauncherView {
    pane_configuration: ModelHandle<PaneConfiguration>,
    focus_handle: Option<PaneFocusHandle>,
    editor: ViewHandle<EditorView>,
    menu: ViewHandle<Menu<AgentLauncherAction>>,
    open_menu: Option<LauncherMenu>,
    cwd: Option<PathBuf>,
    is_powershell: bool,
    folder_button: MouseStateHandle,
    open_terminal_button: MouseStateHandle,
    agent_button: MouseStateHandle,
    model_button: MouseStateHandle,
    effort_button: MouseStateHandle,
    full_access_button: MouseStateHandle,
    attach_button: MouseStateHandle,
    companion_buttons: HashMap<LaunchAgent, MouseStateHandle>,
}

impl AgentLauncherView {
    /// A page for a session in `cwd` whose shell is PowerShell or not.
    pub fn new(cwd: Option<PathBuf>, is_powershell: bool, ctx: &mut ViewContext<Self>) -> Self {
        let pane_configuration = ctx.add_model(|_ctx| PaneConfiguration::new(TITLE));
        let editor = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            let options = SingleLineEditorOptions {
                text: TextOptions::ui_text(Some(PROMPT_FONT_SIZE), appearance),
                // Makes Tab reach this view, to switch agent, instead of typing a tab.
                propagate_and_no_op_vertical_navigation_keys:
                    PropagateAndNoOpNavigationKeys::Always,
                ..Default::default()
            };
            EditorView::single_line(options, ctx)
        });
        ctx.subscribe_to_view(&editor, |me, _, event, ctx| match event {
            EditorEvent::Enter => me.start_agent(ctx),
            EditorEvent::Escape => me.set_open_menu(None, ctx),
            EditorEvent::Navigate(NavigationKey::Tab) => me.cycle_agent(1, ctx),
            EditorEvent::Navigate(NavigationKey::ShiftTab) => me.cycle_agent(-1, ctx),
            _ => {}
        });

        let menu = ctx.add_typed_action_view(|_ctx| {
            Menu::new()
                .with_width(MENU_WIDTH)
                .with_drop_shadow()
                .prevent_interaction_with_other_elements()
        });
        ctx.subscribe_to_view(&menu, |me, _, event, ctx| match event {
            MenuEvent::Close { .. } => me.set_open_menu(None, ctx),
            MenuEvent::ItemSelected | MenuEvent::ItemHovered => {}
        });

        let launcher_model = AgentLauncherModel::handle(ctx);
        ctx.subscribe_to_model(&launcher_model, |me, _, _, ctx| {
            me.refresh_menu(ctx);
            ctx.notify();
        });
        launcher_model.update(ctx, |model, ctx| model.refresh_if_stale(ctx));

        let mut me = Self {
            pane_configuration,
            focus_handle: None,
            editor,
            menu,
            open_menu: None,
            cwd: None,
            is_powershell,
            folder_button: MouseStateHandle::default(),
            open_terminal_button: MouseStateHandle::default(),
            agent_button: MouseStateHandle::default(),
            model_button: MouseStateHandle::default(),
            effort_button: MouseStateHandle::default(),
            full_access_button: MouseStateHandle::default(),
            attach_button: MouseStateHandle::default(),
            companion_buttons: all::<LaunchAgent>()
                .map(|agent| (agent, MouseStateHandle::default()))
                .collect(),
        };
        me.set_folder(cwd, ctx);
        me
    }

    pub fn pane_configuration(&self) -> ModelHandle<PaneConfiguration> {
        self.pane_configuration.clone()
    }

    pub fn focus(&mut self, ctx: &mut ViewContext<Self>) {
        ctx.focus(&self.editor);
    }

    /// The folder and shell the page starts its agent with.
    pub fn snapshot(&self) -> AgentLauncherPaneSnapshot {
        AgentLauncherPaneSnapshot {
            cwd: self.cwd.clone(),
            is_powershell: self.is_powershell,
        }
    }

    fn set_folder(&mut self, cwd: Option<PathBuf>, ctx: &mut ViewContext<Self>) {
        let placeholder = match cwd
            .as_ref()
            .and_then(|cwd| cwd.file_name())
            .map(|name| name.to_string_lossy())
        {
            Some(folder) => format!("What should we build in {folder}?"),
            None => "What should we build?".to_string(),
        };
        self.cwd = cwd;
        self.editor.update(ctx, |editor, ctx| {
            editor.set_placeholder_text(placeholder, ctx);
        });
        ctx.notify();
    }

    fn start_agent(&mut self, ctx: &mut ViewContext<Self>) {
        let prompt = self.editor.as_ref(ctx).buffer_text(ctx);
        let model = AgentLauncherModel::as_ref(ctx);
        let agent = model.selected();
        let command = agent.command(&prompt, &model.options(agent), self.is_powershell);
        let companions = model
            .companions()
            .into_iter()
            .map(|companion| {
                companion.command(&prompt, &model.options(companion), self.is_powershell)
            })
            .collect();
        ctx.emit(AgentLauncherViewEvent::Start {
            cwd: self.cwd.clone(),
            command: Some(command),
            companions,
        });
    }

    fn cycle_agent(&mut self, step: isize, ctx: &mut ViewContext<Self>) {
        AgentLauncherModel::handle(ctx).update(ctx, |model, ctx| model.cycle(step, ctx));
    }

    fn set_open_menu(&mut self, menu: Option<LauncherMenu>, ctx: &mut ViewContext<Self>) {
        if self.open_menu == menu {
            return;
        }
        self.open_menu = menu;
        self.refresh_menu(ctx);
        match menu {
            Some(_) => ctx.focus(&self.menu),
            None => ctx.focus(&self.editor),
        }
        ctx.notify();
    }

    fn refresh_menu(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(open_menu) = self.open_menu else {
            return;
        };
        let appearance = Appearance::as_ref(ctx);
        let theme = appearance.theme();
        let header_color = theme.disabled_text_color(theme.surface_2()).into_solid();
        let model = AgentLauncherModel::as_ref(ctx);
        let items = match open_menu {
            LauncherMenu::Agent => agent_menu_items(model),
            LauncherMenu::Model => model_menu_items(model, header_color),
            LauncherMenu::Effort => effort_menu_items(model, header_color),
        };
        let border = Border::all(1.).with_border_fill(theme.outline());
        self.menu.update(ctx, |menu, ctx| {
            menu.set_border(Some(border));
            menu.set_items(items, ctx);
        });
    }

    fn choose_folder(&mut self, ctx: &mut ViewContext<Self>) {
        let window_id = ctx.window_id();
        let view_id = ctx.view_id();
        ctx.open_file_picker(
            move |result, ctx| {
                if let Ok(paths) = result
                    && let Some(path) = paths.first()
                {
                    ctx.dispatch_typed_action_for_view(
                        window_id,
                        view_id,
                        &AgentLauncherAction::SetFolder(PathBuf::from(path)),
                    );
                }
            },
            FilePickerConfiguration::new().folders_only(),
        );
    }

    fn attach_files(&mut self, ctx: &mut ViewContext<Self>) {
        let window_id = ctx.window_id();
        let view_id = ctx.view_id();
        ctx.open_file_picker(
            move |result, ctx| {
                if let Ok(paths) = result
                    && !paths.is_empty()
                {
                    ctx.dispatch_typed_action_for_view(
                        window_id,
                        view_id,
                        &AgentLauncherAction::InsertPaths(paths),
                    );
                }
            },
            FilePickerConfiguration::new().allow_multi_select(),
        );
    }

    fn render_folder_row(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let sub_text = theme.sub_text_color(theme.background());
        let main_text = theme.main_text_color(theme.background());
        let font = appearance.ui_font_family();
        let folder = match &self.cwd {
            Some(cwd) => display_path(cwd),
            None => "Choose a folder".to_string(),
        };
        let folder_button = Hoverable::new(self.folder_button.clone(), |hover_state| {
            let color = if hover_state.is_hovered() {
                main_text
            } else {
                sub_text
            };
            Flex::row()
                .with_spacing(14.)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(icon(Icon::Folder, color, DETAIL_ICON_SIZE))
                .with_child(
                    Text::new_inline(folder, font, DETAIL_FONT_SIZE)
                        .with_color(color.into())
                        .with_clip(ClipConfig::start())
                        .finish(),
                )
                .finish()
        })
        .on_click(|ctx, _, _| ctx.dispatch_typed_action(AgentLauncherAction::ChooseFolder))
        .with_cursor(Cursor::PointingHand)
        .finish();
        let open_terminal = Hoverable::new(self.open_terminal_button.clone(), |hover_state| {
            let color = if hover_state.is_hovered() {
                main_text
            } else {
                sub_text
            };
            Flex::row()
                .with_spacing(8.)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(icon(Icon::Terminal, color, DETAIL_ICON_SIZE))
                .with_child(
                    Text::new_inline("Open terminal", font, DETAIL_FONT_SIZE)
                        .with_color(color.into())
                        .finish(),
                )
                .finish()
        })
        .on_click(|ctx, _, _| ctx.dispatch_typed_action(AgentLauncherAction::OpenTerminal))
        .with_cursor(Cursor::PointingHand)
        .finish();
        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_spacing(16.)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(Expanded::new(1., Align::new(folder_button).left().finish()).finish())
            .with_child(open_terminal)
            .finish()
    }

    fn render_prompt_row(&self, agent: LaunchAgent, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let main_text = theme.main_text_color(theme.background());
        let logo = agent
            .cli_agent()
            .chrome_logo(main_text)
            .unwrap_or_else(|| Icon::Terminal.to_brasaui_icon(main_text).finish());
        let agent_icon = ConstrainedBox::new(logo)
            .with_width(AGENT_ICON_SIZE)
            .with_height(AGENT_ICON_SIZE)
            .finish();
        let input = TextInput::new(
            self.editor.clone(),
            UiComponentStyles::default()
                .set_background(brasaui::elements::Fill::None)
                .set_border_radius(CornerRadius::with_all(Radius::Pixels(0.)))
                .set_border_width(0.),
        )
        .build()
        .finish();
        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_spacing(PROMPT_INDENT - AGENT_ICON_SIZE)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(agent_icon)
            .with_child(Expanded::new(1., input).finish())
            .finish()
    }

    fn render_controls_row(
        &self,
        model: &AgentLauncherModel,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let sub_text = theme.sub_text_color(theme.background());
        let main_text = theme.main_text_color(theme.background());
        let font = appearance.ui_font_family();
        let agent = model.selected();
        let can_switch_agent = model.agents().len() > 1;

        let agent_button = Hoverable::new(self.agent_button.clone(), |_| {
            let mut row = Flex::row()
                .with_spacing(10.)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(
                    Text::new_inline(agent.display_name(), font, DETAIL_FONT_SIZE + 1.)
                        .with_color(main_text.into())
                        .finish(),
                );
            if can_switch_agent {
                row.add_child(
                    Container::new(icon(Icon::TabKey, sub_text, 13.))
                        .with_horizontal_padding(5.)
                        .with_vertical_padding(3.)
                        .with_background(internal_colors::fg_overlay_2(theme))
                        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
                        .finish(),
                );
            }
            row.finish()
        })
        .on_click(|ctx, _, _| {
            ctx.dispatch_typed_action(AgentLauncherAction::ToggleMenu(LauncherMenu::Agent));
        })
        .with_cursor(Cursor::PointingHand)
        .finish();

        let model_button = self.render_dropdown_button(
            LauncherMenu::Model,
            &self.model_button,
            model_label(model, agent),
            appearance,
        );
        let effort_button = effort_label(model, agent).map(|label| {
            self.render_dropdown_button(
                LauncherMenu::Effort,
                &self.effort_button,
                label,
                appearance,
            )
        });

        let full_access = model.full_access();
        let accent = theme.accent();
        let full_access_button = Hoverable::new(self.full_access_button.clone(), |hover_state| {
            let (glyph, label, color) = if full_access {
                (Icon::ShieldOff, "Full access", accent)
            } else if hover_state.is_hovered() {
                (Icon::Shield, "Ask first", main_text)
            } else {
                (Icon::Shield, "Ask first", sub_text)
            };
            Flex::row()
                .with_spacing(8.)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(icon(glyph, color, DETAIL_ICON_SIZE))
                .with_child(
                    Text::new_inline(label, font, DETAIL_FONT_SIZE + 1.)
                        .with_color(color.into())
                        .finish(),
                )
                .finish()
        })
        .on_click(|ctx, _, _| ctx.dispatch_typed_action(AgentLauncherAction::ToggleFullAccess))
        .with_cursor(Cursor::PointingHand)
        .finish();

        let attach_button = Hoverable::new(self.attach_button.clone(), |hover_state| {
            let color = if hover_state.is_hovered() {
                main_text
            } else {
                sub_text
            };
            icon(Icon::Paperclip, color, DETAIL_ICON_SIZE + 2.)
        })
        .on_click(|ctx, _, _| ctx.dispatch_typed_action(AgentLauncherAction::AttachFiles))
        .with_cursor(Cursor::PointingHand)
        .finish();

        let mut row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_spacing(28.)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(self.with_menu(LauncherMenu::Agent, agent_button))
            .with_child(
                Shrinkable::new(1., self.with_menu(LauncherMenu::Model, model_button)).finish(),
            );
        if let Some(effort_button) = effort_button {
            row.add_child(self.with_menu(LauncherMenu::Effort, effort_button));
        }
        row.with_child(full_access_button)
            .with_child(Expanded::new(1., Empty::new().finish()).finish())
            .with_child(attach_button)
            .finish()
    }

    /// The agents that can also get the prompt, each in a pane of its own beside the selected one.
    fn render_side_by_side_row(
        &self,
        model: &AgentLauncherModel,
        appearance: &Appearance,
    ) -> Option<Box<dyn Element>> {
        let selected = model.selected();
        let others = model
            .agents()
            .into_iter()
            .filter(|agent| *agent != selected)
            .collect::<Vec<_>>();
        if others.is_empty() {
            return None;
        }
        let theme = appearance.theme();
        let sub_text = theme.sub_text_color(theme.background());
        let font = appearance.ui_font_family();
        let mut row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_spacing(10.)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(
                Flex::row()
                    .with_spacing(8.)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(icon(Icon::AgentsBeside, sub_text, DETAIL_ICON_SIZE))
                    .with_child(
                        Text::new_inline("Side by side", font, DETAIL_FONT_SIZE)
                            .with_color(sub_text.into())
                            .finish(),
                    )
                    .finish(),
            );
        for agent in others {
            if let Some(mouse_state) = self.companion_buttons.get(&agent) {
                row.add_child(self.render_companion_chip(
                    agent,
                    model.is_companion(agent),
                    mouse_state,
                    appearance,
                ));
            }
        }
        let companions = model.companions().len();
        if companions > 0 {
            row.add_child(Expanded::new(1., Empty::new().finish()).finish());
            row.add_child(
                Text::new_inline(
                    format!("Enter starts {} agents, one prompt", companions + 1),
                    font,
                    CHIP_FONT_SIZE,
                )
                .with_color(sub_text.into())
                .finish(),
            );
        }
        Some(row.finish())
    }

    fn render_companion_chip(
        &self,
        agent: LaunchAgent,
        is_on: bool,
        mouse_state: &MouseStateHandle,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let sub_text = theme.sub_text_color(theme.background());
        let main_text = theme.main_text_color(theme.background());
        let accent = theme.accent();
        let outline = theme.outline();
        let overlay = internal_colors::fg_overlay_2(theme);
        let font = appearance.ui_font_family();
        Hoverable::new(mouse_state.clone(), move |hover_state| {
            let text_color = if is_on || hover_state.is_hovered() {
                main_text
            } else {
                sub_text
            };
            let mut chip = Flex::row()
                .with_spacing(6.)
                .with_cross_axis_alignment(CrossAxisAlignment::Center);
            if let Some(logo) = agent.cli_agent().chrome_logo(text_color) {
                chip.add_child(
                    ConstrainedBox::new(logo)
                        .with_width(CHIP_ICON_SIZE)
                        .with_height(CHIP_ICON_SIZE)
                        .finish(),
                );
            }
            chip.add_child(
                Text::new_inline(agent.display_name(), font, CHIP_FONT_SIZE)
                    .with_color(text_color.into())
                    .finish(),
            );
            if is_on {
                chip.add_child(icon(Icon::Check, accent, 12.));
            }
            let border = if is_on { accent } else { outline };
            let mut container = Container::new(chip.finish())
                .with_horizontal_padding(10.)
                .with_vertical_padding(5.)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(14.)))
                .with_border(Border::all(1.).with_border_fill(border));
            if is_on || hover_state.is_hovered() {
                container = container.with_background(overlay);
            }
            container.finish()
        })
        .on_click(move |ctx, _, _| {
            ctx.dispatch_typed_action(AgentLauncherAction::ToggleCompanion(agent));
        })
        .with_cursor(Cursor::PointingHand)
        .finish()
    }

    /// A button with `label` and a chevron that opens `menu`.
    fn render_dropdown_button(
        &self,
        menu: LauncherMenu,
        mouse_state: &MouseStateHandle,
        label: String,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let theme = appearance.theme();
        let sub_text = theme.sub_text_color(theme.background());
        let main_text = theme.main_text_color(theme.background());
        let font = appearance.ui_font_family();
        let is_open = self.open_menu == Some(menu);
        Hoverable::new(mouse_state.clone(), |hover_state| {
            let color = if hover_state.is_hovered() || is_open {
                main_text
            } else {
                sub_text
            };
            Flex::row()
                .with_spacing(6.)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(
                    Text::new_inline(label, font, DETAIL_FONT_SIZE + 1.)
                        .with_color(color.into())
                        .finish(),
                )
                .with_child(icon(Icon::ChevronDown, color, 14.))
                .finish()
        })
        .on_click(move |ctx, _, _| {
            ctx.dispatch_typed_action(AgentLauncherAction::ToggleMenu(menu));
        })
        .with_cursor(Cursor::PointingHand)
        .finish()
    }

    /// `button` with `menu` open below it when it is the open one.
    fn with_menu(&self, menu: LauncherMenu, button: Box<dyn Element>) -> Box<dyn Element> {
        if self.open_menu != Some(menu) {
            return button;
        }
        let mut stack = Stack::new();
        stack.add_child(button);
        stack.add_positioned_overlay_child(
            ChildView::new(&self.menu).finish(),
            OffsetPositioning::offset_from_parent(
                vec2f(0., 8.),
                ParentOffsetBounds::WindowByPosition,
                ParentAnchor::BottomLeft,
                ChildAnchor::TopLeft,
            ),
        );
        stack.finish()
    }
}

/// What the model dropdown says for `agent`.
fn model_label(model: &AgentLauncherModel, agent: LaunchAgent) -> String {
    match model.chosen_model(agent) {
        Some(chosen) => chosen.name.clone(),
        None if model.is_loading(agent) && model.models(agent).is_empty() => {
            "Loading models…".to_string()
        }
        None => "Default model".to_string(),
    }
}

/// What the effort dropdown says for `agent`, or `None` when the launcher offers it no efforts.
fn effort_label(model: &AgentLauncherModel, agent: LaunchAgent) -> Option<String> {
    if model.efforts(agent).is_empty() {
        return None;
    }
    Some(match model.effort(agent) {
        Some(effort) => format!("{} effort", capitalized(&effort)),
        None => "Default effort".to_string(),
    })
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn agent_menu_items(model: &AgentLauncherModel) -> Vec<MenuItem<AgentLauncherAction>> {
    model
        .agents()
        .into_iter()
        .map(|agent| {
            let mut fields = MenuItemFields::new(agent.display_name())
                .with_icon_size_override(MENU_ICON_SIZE)
                .with_on_select_action(AgentLauncherAction::Select(agent));
            if let Some(logo) = agent.cli_agent().icon() {
                fields = fields.with_icon(logo);
            }
            if agent == model.selected() {
                fields = fields.with_right_side_icon(Icon::Check);
            }
            MenuItem::Item(fields)
        })
        .collect()
}

fn menu_header(label: &str, color: ColorU) -> MenuItem<AgentLauncherAction> {
    MenuItem::Header {
        fields: MenuItemFields::new(label)
            .with_font_size_override(12.)
            .with_override_text_color(color)
            .with_no_interaction_on_hover(),
        clickable: false,
        right_side_fields: None,
    }
}

fn menu_choice(
    label: String,
    is_selected: bool,
    action: AgentLauncherAction,
) -> MenuItem<AgentLauncherAction> {
    let mut fields = MenuItemFields::new(label).with_on_select_action(action);
    if is_selected {
        fields = fields.with_right_side_icon(Icon::Check);
    }
    MenuItem::Item(fields)
}

fn model_menu_items(
    model: &AgentLauncherModel,
    header_color: ColorU,
) -> Vec<MenuItem<AgentLauncherAction>> {
    let agent = model.selected();
    let chosen_model = model.chosen_model(agent).map(|chosen| chosen.id.clone());
    let mut items = vec![
        menu_header("Model", header_color),
        menu_choice(
            "Default".to_string(),
            chosen_model.is_none(),
            AgentLauncherAction::SelectModel(None),
        ),
    ];
    for agent_model in model.models(agent) {
        items.push(menu_choice(
            agent_model.name.clone(),
            chosen_model.as_deref() == Some(agent_model.id.as_str()),
            AgentLauncherAction::SelectModel(Some(agent_model.id.clone())),
        ));
    }
    if model.is_loading(agent) && model.models(agent).is_empty() {
        items.push(MenuItem::Item(
            MenuItemFields::new("Loading models…").with_disabled(true),
        ));
    }
    items
}

fn effort_menu_items(
    model: &AgentLauncherModel,
    header_color: ColorU,
) -> Vec<MenuItem<AgentLauncherAction>> {
    let agent = model.selected();
    let chosen_effort = model.chosen_effort(agent);
    let mut items = vec![
        menu_header("Effort", header_color),
        menu_choice(
            "Default".to_string(),
            chosen_effort.is_none(),
            AgentLauncherAction::SelectEffort(None),
        ),
    ];
    for effort in model.efforts(agent) {
        items.push(menu_choice(
            capitalized(&effort),
            chosen_effort == Some(effort.as_str()),
            AgentLauncherAction::SelectEffort(Some(effort)),
        ));
    }
    items
}

fn icon(icon: Icon, color: Fill, size: f32) -> Box<dyn Element> {
    ConstrainedBox::new(icon.to_brasaui_icon(color).finish())
        .with_width(size)
        .with_height(size)
        .finish()
}

impl Entity for AgentLauncherView {
    type Event = AgentLauncherViewEvent;
}

impl View for AgentLauncherView {
    fn ui_name() -> &'static str {
        "AgentLauncher"
    }

    fn on_focus(&mut self, focus_ctx: &FocusContext, ctx: &mut ViewContext<Self>) {
        if focus_ctx.is_self_focused() {
            ctx.focus(&self.editor);
        }
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let model = AgentLauncherModel::as_ref(app);
        let agent = model.selected();
        let content = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(self.render_folder_row(appearance))
            .with_child(
                Container::new(self.render_prompt_row(agent, appearance))
                    .with_margin_top(48.)
                    .finish(),
            )
            .with_child(
                Container::new(self.render_controls_row(model, appearance))
                    .with_margin_top(36.)
                    .with_margin_left(PROMPT_INDENT)
                    .finish(),
            );
        let content = match self.render_side_by_side_row(model, appearance) {
            Some(row) => content
                .with_child(
                    Container::new(row)
                        .with_margin_top(22.)
                        .with_margin_left(PROMPT_INDENT)
                        .finish(),
                )
                .finish(),
            None => content.finish(),
        };
        Container::new(
            Align::new(
                ConstrainedBox::new(content)
                    .with_max_width(CONTENT_MAX_WIDTH)
                    .finish(),
            )
            .finish(),
        )
        .with_horizontal_padding(48.)
        .with_padding_bottom(120.)
        .with_background(theme.background())
        .finish()
    }
}

impl TypedActionView for AgentLauncherView {
    type Action = AgentLauncherAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            AgentLauncherAction::OpenTerminal => ctx.emit(AgentLauncherViewEvent::Start {
                cwd: self.cwd.clone(),
                command: None,
                companions: Vec::new(),
            }),
            AgentLauncherAction::ChooseFolder => self.choose_folder(ctx),
            AgentLauncherAction::SetFolder(path) => {
                self.set_folder(Some(path.clone()), ctx);
                ctx.focus(&self.editor);
            }
            AgentLauncherAction::ToggleMenu(menu) => {
                let menu = (self.open_menu != Some(*menu)).then_some(*menu);
                self.set_open_menu(menu, ctx);
            }
            AgentLauncherAction::Select(agent) => {
                let agent = *agent;
                AgentLauncherModel::handle(ctx).update(ctx, |model, ctx| model.select(agent, ctx));
                self.set_open_menu(None, ctx);
            }
            AgentLauncherAction::ToggleCompanion(agent) => {
                let agent = *agent;
                AgentLauncherModel::handle(ctx)
                    .update(ctx, |model, ctx| model.toggle_companion(agent, ctx));
                ctx.focus(&self.editor);
            }
            AgentLauncherAction::SelectModel(model_id) => {
                let model_id = model_id.clone();
                AgentLauncherModel::handle(ctx).update(ctx, |model, ctx| {
                    model.set_model(model.selected(), model_id, ctx);
                });
                self.set_open_menu(None, ctx);
            }
            AgentLauncherAction::SelectEffort(effort) => {
                let effort = effort.clone();
                AgentLauncherModel::handle(ctx).update(ctx, |model, ctx| {
                    model.set_effort(model.selected(), effort, ctx);
                });
                self.set_open_menu(None, ctx);
            }
            AgentLauncherAction::ToggleFullAccess => {
                AgentLauncherModel::handle(ctx)
                    .update(ctx, |model, ctx| model.toggle_full_access(ctx));
                ctx.focus(&self.editor);
            }
            AgentLauncherAction::AttachFiles => self.attach_files(ctx),
            AgentLauncherAction::InsertPaths(paths) => {
                let text = paths
                    .iter()
                    .map(|path| {
                        if path.contains(' ') {
                            format!("\"{path}\" ")
                        } else {
                            format!("{path} ")
                        }
                    })
                    .collect::<String>();
                self.editor
                    .update(ctx, |editor, ctx| editor.user_insert(&text, ctx));
                ctx.focus(&self.editor);
            }
        }
    }
}

impl BackingView for AgentLauncherView {
    type PaneHeaderOverflowMenuAction = AgentLauncherAction;
    type CustomAction = AgentLauncherAction;
    type AssociatedData = ();

    fn handle_pane_header_overflow_menu_action(
        &mut self,
        action: &Self::PaneHeaderOverflowMenuAction,
        ctx: &mut ViewContext<Self>,
    ) {
        self.handle_action(action, ctx);
    }

    fn handle_custom_action(&mut self, action: &Self::CustomAction, ctx: &mut ViewContext<Self>) {
        self.handle_action(action, ctx);
    }

    fn close(&mut self, ctx: &mut ViewContext<Self>) {
        ctx.emit(AgentLauncherViewEvent::Pane(PaneEvent::Close));
    }

    fn focus_contents(&mut self, ctx: &mut ViewContext<Self>) {
        self.focus(ctx);
    }

    fn should_render_header(&self, _app: &AppContext) -> bool {
        false
    }

    fn render_header_content(
        &self,
        _ctx: &view::HeaderRenderContext<'_>,
        _app: &AppContext,
    ) -> HeaderContent {
        HeaderContent::Standard(StandardHeader {
            title: TITLE.to_string(),
            title_secondary: None,
            title_style: None,
            title_clip_config: ClipConfig::start(),
            title_max_width: None,
            left_of_title: None,
            right_of_title: None,
            left_of_overflow: None,
            options: StandardHeaderOptions::default(),
        })
    }

    fn set_focus_handle(&mut self, focus_handle: PaneFocusHandle, _ctx: &mut ViewContext<Self>) {
        self.focus_handle = Some(focus_handle);
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
