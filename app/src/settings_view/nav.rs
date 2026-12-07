use brasa_core::ui::theme::color::internal_colors;
use brasaui::elements::{
    ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Element, Expanded, Flex,
    Hoverable, MainAxisSize, MouseStateHandle, ParentElement, Radius, Text,
};
use brasaui::fonts::{Properties, Weight};
use brasaui::platform::Cursor;

use super::SettingsSection;
use super::settings_page::{MatchData, NAV_ITEM_LEFT_MARGIN};
use crate::appearance::Appearance;
use crate::ui_components::icons::Icon;

const NAV_ICON_SIZE: f32 = 16.;
const NAV_ICON_GAP: f32 = 10.;
const NAV_ROW_HORIZONTAL_PADDING: f32 = 10.;
const NAV_ROW_VERTICAL_PADDING: f32 = 7.;
const NAV_ROW_RADIUS: f32 = 8.;
const NAV_ROW_GAP: f32 = 2.;
const NAV_HEADING_FONT_SIZE: f32 = 10.;

/// Left margin for subpage items inside an umbrella, which lines their labels up with the labels
/// of the rows that have icons.
const SUBPAGE_LEFT_MARGIN: f32 = NAV_ITEM_LEFT_MARGIN + NAV_ICON_SIZE + NAV_ICON_GAP;

/// The icon a settings page has in the sidebar.
pub fn section_icon(section: SettingsSection) -> Icon {
    match section {
        SettingsSection::Appearance => Icon::PaintBrush,
        SettingsSection::Features => Icon::Sliders,
        SettingsSection::Keybindings => Icon::Keyboard,
        SettingsSection::EditorAndCodeReview => Icon::Code2,
        SettingsSection::Scripting => Icon::SlashCommands,
        SettingsSection::About => Icon::Info,
        SettingsSection::Account
        | SettingsSection::BillingAndUsage
        | SettingsSection::Privacy
        | SettingsSection::Referrals
        | SettingsSection::SharedBlocks
        | SettingsSection::Teams
        | SettingsSection::BrasaDrive
        | SettingsSection::Brasify
        | SettingsSection::BrasaAgent
        | SettingsSection::AgentProfiles
        | SettingsSection::AgentMCPServers
        | SettingsSection::Knowledge
        | SettingsSection::ThirdPartyCLIAgents
        | SettingsSection::CodeIndexing
        | SettingsSection::CloudEnvironments
        | SettingsSection::BrasaCloudAgentAPIKeys => Icon::Gear,
    }
}

/// A row of the sidebar: an optional icon and a label on a rounded background that lights up
/// while hovered or while its page is open. The whole row is one click target.
pub fn render_nav_row(
    mouse_state: MouseStateHandle,
    icon: Option<Icon>,
    label: String,
    trailing_icon: Option<Icon>,
    is_active: bool,
    left_margin: f32,
    appearance: &Appearance,
) -> Hoverable {
    let theme = appearance.theme();
    let text_color = if is_active {
        theme.active_ui_text_color()
    } else {
        theme.nonactive_ui_text_color()
    };
    let icon_color = if is_active {
        theme.accent()
    } else {
        text_color
    };
    Hoverable::new(mouse_state, |mouse| {
        let mut row = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_main_axis_size(MainAxisSize::Max);
        if let Some(icon) = icon {
            row.add_child(
                Container::new(
                    ConstrainedBox::new(icon.to_brasaui_icon(icon_color).finish())
                        .with_width(NAV_ICON_SIZE)
                        .with_height(NAV_ICON_SIZE)
                        .finish(),
                )
                .with_margin_right(NAV_ICON_GAP)
                .finish(),
            );
        }
        let mut text = Text::new_inline(
            label,
            appearance.ui_font_family(),
            appearance.ui_font_size(),
        )
        .with_color(text_color.into_solid());
        if is_active {
            text = text.with_style(Properties::default().weight(Weight::Semibold));
        }
        row.add_child(Expanded::new(1., text.finish()).finish());
        if let Some(trailing_icon) = trailing_icon {
            row.add_child(
                ConstrainedBox::new(trailing_icon.to_brasaui_icon(text_color).finish())
                    .with_width(14.)
                    .with_height(14.)
                    .finish(),
            );
        }
        let mut container = Container::new(row.finish())
            .with_horizontal_padding(NAV_ROW_HORIZONTAL_PADDING)
            .with_vertical_padding(NAV_ROW_VERTICAL_PADDING)
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(NAV_ROW_RADIUS)))
            .with_margin_left(left_margin)
            .with_margin_right(NAV_ITEM_LEFT_MARGIN)
            .with_margin_bottom(NAV_ROW_GAP);
        if is_active {
            container = container.with_background(internal_colors::fg_overlay_2(theme));
        } else if mouse.is_hovered() {
            container = container.with_background(internal_colors::fg_overlay_1(theme));
        }
        container.finish()
    })
    .with_cursor(Cursor::PointingHand)
}

/// A small label over a group of sidebar rows.
pub fn render_nav_heading(label: &str, appearance: &Appearance) -> Box<dyn Element> {
    Container::new(
        Text::new_inline(
            label.to_uppercase(),
            appearance.ui_font_family(),
            NAV_HEADING_FONT_SIZE,
        )
        .with_style(Properties::default().weight(Weight::Semibold))
        .with_color(appearance.theme().nonactive_ui_text_color().into_solid())
        .finish(),
    )
    .with_margin_left(NAV_ITEM_LEFT_MARGIN + NAV_ROW_HORIZONTAL_PADDING)
    .with_margin_top(14.)
    .with_margin_bottom(6.)
    .finish()
}

/// A collapsible group of settings subpages in the sidebar.
pub struct SettingsUmbrella {
    pub label: &'static str,
    pub icon: Option<Icon>,
    pub subpages: Vec<SettingsSection>,
    pub expanded: bool,
    /// Saved expanded state from before search began, restored when search is cleared.
    pub pre_search_expanded: Option<bool>,
    pub button_state_handle: MouseStateHandle,
    pub subpage_button_states: Vec<MouseStateHandle>,
}

impl SettingsUmbrella {
    pub fn new(label: &'static str, subpages: Vec<SettingsSection>) -> Self {
        let subpage_count = subpages.len();
        Self {
            label,
            icon: None,
            subpages,
            expanded: false,
            pre_search_expanded: None,
            button_state_handle: MouseStateHandle::default(),
            subpage_button_states: (0..subpage_count)
                .map(|_| MouseStateHandle::default())
                .collect(),
        }
    }

    pub fn with_icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn toggle(&mut self) {
        self.expanded = !self.expanded;
    }

    /// Returns true if `section` is one of this umbrella's subpages.
    pub fn contains(&self, section: SettingsSection) -> bool {
        self.subpages.contains(&section)
    }

    /// Render the umbrella header row: its icon, label and a chevron.
    pub fn render_umbrella_row(&self, appearance: &Appearance) -> Hoverable {
        let chevron_icon = if self.expanded {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        };
        render_nav_row(
            self.button_state_handle.clone(),
            self.icon,
            self.label.to_string(),
            Some(chevron_icon),
            false,
            NAV_ITEM_LEFT_MARGIN,
            appearance,
        )
    }

    /// Render a single subpage button within this umbrella.
    pub fn render_subpage_button(
        &self,
        index: usize,
        appearance: &Appearance,
        match_data: MatchData,
        is_active: bool,
    ) -> Option<Hoverable> {
        let section = self.subpages.get(index)?;
        let mouse_state = self.subpage_button_states.get(index)?.clone();
        Some(render_nav_row(
            mouse_state,
            None,
            section.to_string() + &match_data.to_string(),
            None,
            is_active,
            SUBPAGE_LEFT_MARGIN,
            appearance,
        ))
    }
}

/// A sidebar navigation item: either a direct page link or a collapsible umbrella.
pub enum SettingsNavItem {
    /// A top-level page that is rendered directly in the sidebar.
    Page(SettingsSection),
    /// A collapsible group header whose children are subpage sections.
    Umbrella(SettingsUmbrella),
    /// A label over the items that follow it, up to the next one.
    Heading(&'static str),
}
