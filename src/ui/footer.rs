use iced::widget::{Row, button, container, row, space, text};
use iced::{Center, Element};

use crate::app::{DevDeck, Message, View};
use crate::services::State;
use crate::theme;
use crate::ui::{dot, meter};

const SERVICES_SHOWN: usize = 5;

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

    let trailing: Element<'_, Message> = if let Some((notice, _)) = &state.notice {
        text(notice.as_str()).size(11).color(theme::INK).into()
    } else if !state.snapshot.limits.is_empty() {
        Row::with_children(state.snapshot.limits.iter().map(|limit| {
            let tint = if limit.used > 0.75 { theme::AMBER } else { theme::SECONDARY };

            row![
                text(format!("{} {}", limit.agent.name(), limit.label)).size(11).color(theme::MUTED),
                meter(limit.used, tint, 34.0),
                text(format!("{:.0}%", limit.used * 100.0)).size(10).font(theme::MONO).color(theme::FAINT),
            ]
            .spacing(6)
            .align_y(Center)
            .into()
        }))
        .spacing(18)
        .into()
    } else {
        let names: Vec<&str> = state.snapshot.sources.iter().map(|agent| agent.name()).collect();
        let label = if names.is_empty() { String::new() } else { format!("Watching {}", names.join(" · ")) };

        text(label).size(11).color(theme::FAINT).into()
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
