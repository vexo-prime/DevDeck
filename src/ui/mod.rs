pub mod detail;
pub mod footer;
pub mod services;
pub mod tasks;
pub mod titlebar;

use iced::mouse::Interaction;
use iced::widget::text::Wrapping;
use iced::widget::{Space, button, column, container, mouse_area, row, stack, text};
use iced::window::Direction;
use iced::{Center, Color, Element, Fill, Length};

use crate::app::{DevDeck, Message};
use crate::icon::{Icon, icon};
use crate::model::{EventKind, Status};
use crate::theme;

pub fn dot<'a>(color: Color, size: f32) -> Element<'a, Message> {
    container(Space::new()).width(size).height(size).style(theme::fill(color, size / 2.0)).into()
}

impl Status {
    pub fn tint(self) -> Color {
        match self {
            Status::Waiting => theme::AMBER,
            Status::Failed => theme::RED,
            Status::Running => theme::BLUE,
            Status::Done => theme::GREEN,
        }
    }
}

impl EventKind {
    pub fn tint(self) -> Color {
        match self {
            EventKind::Ask => theme::AMBER,
            EventKind::Fail => theme::RED,
            EventKind::You => theme::BLUE,
            EventKind::Reply => theme::INK,
            EventKind::Read | EventKind::Edit | EventKind::Command | EventKind::Tool => theme::SECONDARY,
        }
    }
}

pub fn clock_time(now: u64, at: u64) -> String {
    let age = now.saturating_sub(at) / 1000;

    match age {
        0..60 => format!("-{age}s"),
        60..3600 => format!("-{}m", age / 60),
        _ => format!("-{}h", age / 3600),
    }
}

pub fn status_dot<'a>(status: Status, pulse: f32, fade: f32) -> Element<'a, Message> {
    let tint = status.tint();

    if matches!(status, Status::Running | Status::Waiting) {
        container(dot(theme::fade(tint, fade), 6.0))
            .center(14)
            .style(theme::fill(theme::fade(tint, (0.08 + 0.2 * pulse) * fade), 7.0))
            .into()
    } else {
        container(dot(theme::fade(tint, 0.85 * fade), 6.0)).center(14).into()
    }
}

pub fn caption<'a>(label: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    text(label).size(11).font(theme::MEDIUM).color(theme::MUTED).into()
}

pub fn kbd<'a>(label: &'a str) -> Element<'a, Message> {
    container(text(label).size(10).font(theme::MONO).wrapping(Wrapping::None))
        .padding([1, 5])
        .style(theme::chip)
        .into()
}

pub fn quiet<'a>(glyph: Icon, label: &'a str, message: Message) -> Element<'a, Message> {
    button(
        row![
            icon(glyph, 13.0, theme::SECONDARY),
            text(label).size(12).font(theme::MEDIUM).wrapping(Wrapping::None)
        ]
        .spacing(7)
        .align_y(Center),
    )
    .padding([7, 11])
    .style(theme::outline)
    .on_press(message)
    .into()
}

pub fn primary<'a>(
    state: &DevDeck,
    glyph: Icon,
    label: &'a str,
    width: f32,
    message: Message,
) -> Element<'a, Message> {
    let base = button(
        container(
            row![icon(glyph, 14.0, theme::BUTTON_INK), text(label).size(13).font(theme::SEMIBOLD)]
                .spacing(8)
                .align_y(Center),
        )
        .center_x(Fill),
    )
    .padding([8, 12])
    .width(width)
    .style(theme::primary)
    .on_press(message);

    let progress = state.shine.interpolate(0.0, 1.0, state.now);
    let strength = (progress * std::f32::consts::PI).sin();
    let travel = (width + 40.0) * progress - 40.0;

    let sheen = container(
        row![
            Space::new().width(travel.max(0.0)),
            container(Space::new())
                .width((40.0 + travel.min(0.0)).max(0.0))
                .height(Fill)
                .style(theme::sheen(strength)),
        ]
        .height(Fill),
    )
    .width(width)
    .height(Fill)
    .clip(true);

    mouse_area(stack![base, sheen]).on_enter(Message::Shine(true)).on_exit(Message::Shine(false)).into()
}

pub fn switch<'a>(state: &DevDeck, index: usize) -> Element<'a, Message> {
    let progress = state.switches.get(index).map_or(0.0, |switch| switch.interpolate(0.0, 1.0, state.now));
    let track = theme::mix(theme::white(0.13), theme::BUTTON, progress);
    let knob = theme::mix(color_of(0xbdbdbd), color_of(0x161616), progress);

    button(
        container(
            row![Space::new().width(3.0 + 13.0 * progress), dot(knob, 12.0)].height(Fill).align_y(Center),
        )
        .width(32)
        .height(18)
        .style(theme::fill(track, 9.0)),
    )
    .padding(0)
    .style(theme::bare)
    .on_press(Message::ToggleService(index))
    .into()
}

fn color_of(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub fn meter<'a>(value: f32, tint: Color, width: f32) -> Element<'a, Message> {
    container(
        container(Space::new())
            .width(Length::Fixed((width * value.clamp(0.0, 1.0)).max(2.0)))
            .height(Fill)
            .style(theme::fill(tint, 1.5)),
    )
    .width(width)
    .height(3)
    .style(theme::fill(theme::white(0.08), 1.5))
    .into()
}

pub fn elapsed(seconds: u64) -> String {
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let seconds = seconds % 60;

    if hours > 0 { format!("{hours}h {minutes:02}m") } else { format!("{minutes:02}:{seconds:02}") }
}

pub fn edges<'a>() -> Element<'a, Message> {
    let edge = |direction: Direction, interaction: Interaction, width: Length, height: Length| {
        mouse_area(Space::new().width(width).height(height))
            .on_press(Message::Resize(direction))
            .interaction(interaction)
    };

    column![
        edge(Direction::North, Interaction::ResizingVertically, Fill, Length::Fixed(4.0)),
        row![
            edge(Direction::West, Interaction::ResizingHorizontally, Length::Fixed(4.0), Fill),
            Space::new().width(Fill),
            edge(Direction::East, Interaction::ResizingHorizontally, Length::Fixed(4.0), Fill),
        ]
        .height(Fill),
        row![
            edge(Direction::South, Interaction::ResizingVertically, Fill, Length::Fixed(4.0)),
            edge(
                Direction::SouthEast,
                Interaction::ResizingDiagonallyDown,
                Length::Fixed(12.0),
                Length::Fixed(4.0)
            ),
        ],
    ]
    .into()
}
