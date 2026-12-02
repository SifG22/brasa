//! A compact card for the sidebar: how much of one agent's plan is left, or what it spent this week.

use std::collections::HashMap;

use brasaui::elements::{
    Align, Border, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Expanded, Flex,
    Hoverable, MainAxisAlignment, MainAxisSize, MouseStateHandle, ParentElement, Radius, Text,
};
use brasaui::fonts::FamilyId;
use brasaui::platform::Cursor;
use brasaui::{AppContext, Element, SingletonEntity};
use chrono::{Duration, Local, NaiveDate, Utc};
use enum_iterator::all;
use pathfinder_color::ColorU;

use super::collect::UsageAgent;
use super::limits::{LimitWindow, PlanLimits};
use super::model::{AgentUsageModel, WeekUsage};
use super::stats::{format_count, format_tokens, token_total};
use super::view::{
    BRASA_ORANGE, Palette, agent_icon, bold, format_reset, hidden_agents, progress_bar, text,
    vertical_bar, weekday_letter, with_alpha,
};
use crate::appearance::Appearance;
use crate::workspace::WorkspaceAction;

const CARD_PADDING: f32 = 12.;
const CHART_HEIGHT: f32 = 34.;
const AGENT_BUTTON_SIZE: f32 = 26.;
const AGENT_ICON_SIZE: f32 = 14.;

pub struct SidebarUsageCardState {
    card_mouse_state: MouseStateHandle,
    agent_buttons: HashMap<UsageAgent, MouseStateHandle>,
}

impl Default for SidebarUsageCardState {
    fn default() -> Self {
        Self {
            card_mouse_state: MouseStateHandle::default(),
            agent_buttons: all::<UsageAgent>()
                .map(|agent| (agent, MouseStateHandle::default()))
                .collect(),
        }
    }
}

/// The card and, under it, one button per agent to choose which one it shows; the chosen agent's
/// button hides the card again. Without `shows_card` only the buttons are left, to bring it back.
/// The card shows `chosen` when it has anything to show, otherwise the most used agent.
/// `None` while there is nothing to show: no history read yet, or no agent used this week.
pub fn render_sidebar_usage_card(
    state: &SidebarUsageCardState,
    chosen: Option<UsageAgent>,
    shows_card: bool,
    app: &AppContext,
) -> Option<Box<dyn Element>> {
    if !app.has_singleton_model::<AgentUsageModel>() {
        return None;
    }
    let model = AgentUsageModel::as_ref(app);
    let hidden = hidden_agents(app);
    let agents: Vec<UsageAgent> = all::<UsageAgent>()
        .filter(|agent| !hidden.contains(agent))
        .filter(|agent| model.weeks().contains_key(agent) || model.plan_limits(*agent).is_some())
        .collect();
    let most_used = agents.iter().copied().max_by_key(|agent| {
        model
            .weeks()
            .get(agent)
            .map_or(0, |week| token_total(&week.totals))
    })?;
    let selected = chosen
        .filter(|agent| agents.contains(agent))
        .unwrap_or(most_used);

    let appearance = Appearance::as_ref(app);
    let palette = Palette::new(appearance);
    let font = appearance.ui_font_family();

    let limits = model.plan_limits(selected);
    let window = limits.and_then(|limits| limits.weekly.as_ref().or(limits.session.as_ref()));
    let (detail, body) = match (limits, window) {
        (Some(limits), Some(window)) => (
            limits.plan.clone().unwrap_or_else(|| "Plan".to_string()),
            render_limit_window(window, limits, &palette, font),
        ),
        (Some(_), None) | (None, Some(_)) | (None, None) => (
            "7 days".to_string(),
            render_week(model.weeks().get(&selected), &palette, font),
        ),
    };

    let (icon, icon_color) = agent_icon(selected, &palette);
    let header = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_spacing(8.)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_child(
            ConstrainedBox::new(icon.to_brasaui_logo(icon_color.into()))
                .with_width(16.)
                .with_height(16.)
                .finish(),
        )
        .with_child(
            Expanded::new(
                1.,
                Text::new(selected.display_name(), font, 13.)
                    .with_color(palette.text)
                    .with_style(bold())
                    .soft_wrap(false)
                    .finish(),
            )
            .finish(),
        )
        .with_child(text(detail, font, 11., palette.faint))
        .finish();
    let content = Flex::column()
        .with_spacing(8.)
        .with_child(header)
        .with_child(body)
        .finish();

    let card = Hoverable::new(state.card_mouse_state.clone(), |hover_state| {
        let border = if hover_state.is_hovered() {
            with_alpha(palette.text, 70)
        } else {
            palette.border
        };
        Container::new(content)
            .with_uniform_padding(CARD_PADDING)
            .with_background_color(palette.card)
            .with_border(Border::all(1.).with_border_color(border))
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(10.)))
            .finish()
    })
    .on_click(|ctx, _, _| ctx.dispatch_typed_action(WorkspaceAction::OpenAgentUsage))
    .with_cursor(Cursor::PointingHand)
    .finish();

    let mut column = Flex::column().with_spacing(6.);
    if shows_card {
        column.add_child(card);
    }
    let mut row = Flex::row().with_spacing(2.);
    for agent in agents {
        if let Some(mouse_state) = state.agent_buttons.get(&agent) {
            row.add_child(agent_button(
                mouse_state.clone(),
                agent,
                shows_card && agent == selected,
                &palette,
            ));
        }
    }
    column.add_child(row.finish());
    Some(
        Container::new(column.finish())
            .with_horizontal_padding(8.)
            .with_padding_top(6.)
            .with_padding_bottom(8.)
            .finish(),
    )
}

fn agent_button(
    mouse_state: MouseStateHandle,
    agent: UsageAgent,
    is_selected: bool,
    palette: &Palette,
) -> Box<dyn Element> {
    let (icon, brand_color) = agent_icon(agent, palette);
    let track = palette.track;
    let faint = palette.faint;
    Hoverable::new(mouse_state, |hover_state| {
        let logo = if is_selected || hover_state.is_hovered() {
            icon.to_brasaui_logo(brand_color.into())
        } else {
            icon.to_brasaui_icon(faint.into()).finish()
        };
        let mut button = Container::new(
            ConstrainedBox::new(logo)
                .with_width(AGENT_ICON_SIZE)
                .with_height(AGENT_ICON_SIZE)
                .finish(),
        )
        .with_uniform_padding((AGENT_BUTTON_SIZE - AGENT_ICON_SIZE) / 2.)
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)));
        if is_selected {
            button = button.with_background_color(track);
        }
        button.finish()
    })
    .on_click(move |ctx, _, _| {
        ctx.dispatch_typed_action(if is_selected {
            WorkspaceAction::ToggleVerticalTabsShowAgentUsage
        } else {
            WorkspaceAction::SelectSidebarUsageAgent(agent)
        });
    })
    .with_cursor(Cursor::PointingHand)
    .finish()
}

/// `42%`, or `<1%` for a share too small to round up to 1%.
fn percent_text(percent: f32) -> String {
    if percent > 0. && percent < 1. {
        "<1%".to_string()
    } else {
        format!("{percent:.0}%")
    }
}

fn headline(value: String, caption: &str, palette: &Palette, font: FamilyId) -> Box<dyn Element> {
    Flex::row()
        .with_spacing(6.)
        .with_cross_axis_alignment(CrossAxisAlignment::End)
        .with_child(
            Text::new(value, font, 26.)
                .with_color(palette.text)
                .with_style(bold())
                .soft_wrap(false)
                .finish(),
        )
        .with_child(
            Container::new(text(caption, font, 12., palette.sub))
                .with_padding_bottom(4.)
                .finish(),
        )
        .finish()
}

/// One bar per value with the weekday under it; today's letter stands out.
fn day_chart(
    days: impl Iterator<Item = (NaiveDate, f32, ColorU)>,
    palette: &Palette,
    font: FamilyId,
) -> Box<dyn Element> {
    let today = Local::now().date_naive();
    let mut bars = Flex::row().with_spacing(4.);
    let mut labels = Flex::row().with_spacing(4.);
    for (date, fraction, color) in days {
        bars.add_child(
            Expanded::new(1., vertical_bar(fraction.clamp(0., 1.), color, true)).finish(),
        );
        let label_color = if date == today {
            palette.text
        } else {
            palette.faint
        };
        labels.add_child(
            Expanded::new(
                1.,
                Align::new(text(weekday_letter(date), font, 10., label_color)).finish(),
            )
            .finish(),
        );
    }
    Flex::column()
        .with_spacing(3.)
        .with_child(
            Container::new(
                ConstrainedBox::new(bars.finish())
                    .with_height(CHART_HEIGHT)
                    .finish(),
            )
            .with_border(Border::bottom(1.).with_border_color(palette.border))
            .finish(),
        )
        .with_child(labels.finish())
        .finish()
}

fn render_limit_window(
    window: &LimitWindow,
    limits: &PlanLimits,
    palette: &Palette,
    font: FamilyId,
) -> Box<dyn Element> {
    let now = Utc::now();
    let caption = if window.length >= Duration::days(6) {
        "left this week"
    } else {
        "left in this window"
    };
    if window.expired {
        return Flex::column()
            .with_spacing(6.)
            .with_child(headline("100%".to_string(), caption, palette, font))
            .with_child(progress_bar(
                1.,
                palette.limit_color(100.),
                palette.track,
                5.,
            ))
            .with_child(text(
                "Not used since its last reset",
                font,
                11.,
                palette.sub,
            ))
            .finish();
    }

    let used = window.used_percent.clamp(0., 100.);
    let left = 100. - used;
    let color = palette.limit_color(left);
    let mut column = Flex::column()
        .with_spacing(6.)
        .with_child(headline(format!("{left:.0}%"), caption, palette, font))
        .with_child(progress_bar(left / 100., color, palette.track, 5.))
        .with_child(
            Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_main_axis_alignment(MainAxisAlignment::SpaceBetween)
                .with_child(text(
                    format!("{} used", percent_text(used)),
                    font,
                    11.,
                    palette.sub,
                ))
                .with_child(text(
                    format!("Resets {}", format_reset(window.resets_at, now)),
                    font,
                    11.,
                    palette.sub,
                ))
                .finish(),
        );
    if window.length >= Duration::days(2) {
        column.add_child(day_chart(
            window
                .days(now)
                .into_iter()
                .map(|day| match day.used_percent {
                    Some(used) => (day.date, used / 100., color),
                    None => (
                        day.date,
                        day.projected_percent / 100.,
                        with_alpha(color, 60),
                    ),
                }),
            palette,
            font,
        ));
    }
    let (forecast, forecast_color) = match window.runs_out_at(now) {
        Some(time) => (
            format!("At this pace it runs out {}", format_reset(time, now)),
            palette.red,
        ),
        None => (
            format!(
                "At this pace, {} used by the reset",
                percent_text(window.projected_percent(now).min(100.))
            ),
            palette.faint,
        ),
    };
    column.add_child(text(forecast, font, 11., forecast_color));
    if let Some(notice) = &limits.notice {
        column.add_child(text(notice.clone(), font, 10., palette.faint));
    }
    column.finish()
}

fn render_week(week: Option<&WeekUsage>, palette: &Palette, font: FamilyId) -> Box<dyn Element> {
    let Some(week) = week else {
        return text("No activity this week", font, 12., palette.sub);
    };
    let max = week
        .days
        .iter()
        .map(|day| token_total(&day.totals))
        .max()
        .unwrap_or(0)
        .max(1);
    let today = week.days.last().map_or(0, |day| token_total(&day.totals));
    let tasks = match week.totals.tasks {
        1 => "1 task".to_string(),
        tasks => format!("{} tasks", format_count(tasks)),
    };
    Flex::column()
        .with_spacing(6.)
        .with_child(headline(
            format_tokens(token_total(&week.totals)),
            "tokens this week",
            palette,
            font,
        ))
        .with_child(day_chart(
            week.days.iter().map(|day| {
                let tokens = token_total(&day.totals);
                (day.date, tokens as f32 / max as f32, BRASA_ORANGE)
            }),
            palette,
            font,
        ))
        .with_child(text(
            format!("{tasks} · {} today", format_tokens(today)),
            font,
            11.,
            palette.faint,
        ))
        .finish()
}
