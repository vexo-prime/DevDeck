use iced::widget::text::Wrapping;
use iced::widget::{Row, button, container, row, space, text};
use iced::{Center, Element};

use crate::app::{DevDeck, Message, View};
use crate::services::State;
use crate::theme;
use crate::ui::{dot, meter};

const SERVICES_SHOWN: usize = 3;

fn limits(state: &DevDeck) -> Element<'_, Message> {
    let mut line = Row::new().spacing(16).align_y(Center);

    for limit in state.limits() {
        let tint = if limit.used > 0.75 { theme::AMBER } else { theme::SECONDARY };
        let name = limit.agent.name().split(' ').next().unwrap_or_default();

        line = line.push(
            row![
                text(format!("{name} {}", limit.label)).size(11).color(theme::MUTED),
                meter(limit.used, tint, 34.0),
                text(format!("{:.0}%", limit.used * 100.0))
                    .size(11)
                    .font(theme::MONO)
                    .color(theme::SECONDARY),
            ]
            .spacing(6)
            .align_y(Center),
        );
    }

    let problems = state.limit_problems();

    if !problems.is_empty() {
        line = line.push(text(problems.join(" · ")).size(11).color(theme::AMBER).wrapping(Wrapping::None));
    } else if state.is_fetching_limits() && state.limits().is_empty() {
        line = line.push(text("Loading limits…").size(11).color(theme::MUTED));
    }

    let (label, enable) =
        if state.memory.live_limits { ("Live limits: on", false) } else { ("Show live limits", true) };

    line.push(
        button(text(label).size(11).wrapping(Wrapping::None))
            .padding([3, 8])
            .style(theme::outline)
            .on_press(Message::LiveLimits(enable)),
    )
    .into()
}

pub fn view(state: &DevDeck) -> Element<'_, Message> {
    let services: Element<'_, Message> = if state.supervisor.services.is_empty() {
        text("Set up services →").size(11).color(theme::MUTED).into()
    } else {
        Row::with_children(state.supervisor.services.iter().take(SERVICES_SHOWN).map(|service| {
            let tint = match service.state {
                State::Running => theme::GREEN,
                State::Starting | State::External => theme::AMBER,
                State::Crashed(_) => theme::RED,
                State::Stopped => theme::FAINT,
            };

            row![dot(tint, 6.0), text(service.spec.name.as_str()).size(11).color(theme::MUTED)]
                .spacing(6)
                .align_y(Center)
                .into()
        }))
        .spacing(16)
        .into()
    };

    let trailing: Element<'_, Message> = match &state.notice {
        Some((notice, _)) => text(notice.as_str()).size(11).color(theme::INK).into(),
        None => limits(state),
    };

    container(
        row![
            button(services).padding([4, 6]).style(theme::ghost).on_press(Message::Show(View::Services)),
            space::horizontal(),
            trailing,
        ]
        .align_y(Center),
    )
    .padding([0, 14])
    .height(32)
    .center_y(32)
    .into()
}
