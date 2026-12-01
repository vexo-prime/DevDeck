use iced::widget::text::Wrapping;
use iced::widget::{Column, column, container, row, scrollable, text};
use iced::{Center, Element, Fill, Padding};

use crate::app::{DevDeck, Message};
use crate::config::ServiceSpec;
use crate::icon::Icon;
use crate::services::{Level, State};
use crate::theme;
use crate::ui::{caption, clock_time, elapsed, quiet, switch};

const LOG_SHOWN: usize = 60;
const SUGGESTIONS_SHOWN: usize = 6;

pub fn view(state: &DevDeck) -> Element<'_, Message> {
    let entrance = state.swap.interpolate(0.0, 1.0, state.now);
    let services = &state.supervisor.services;
    let running = services.iter().filter(|service| service.state.is_on()).count();

    let subtitle = if services.is_empty() {
        "Run your site, API or database from here instead of keeping a terminal open for each".to_string()
    } else {
        format!("{running} of {} running · flip a switch to start or stop", services.len())
    };

    let mut header = row![
        column![
            text("Services").size(22).font(theme::MEDIUM).color(theme::fade(theme::INK, entrance)),
            text(subtitle).size(13).color(theme::fade(theme::MUTED, entrance)),
        ]
        .spacing(4)
        .width(Fill),
    ]
    .spacing(8)
    .align_y(Center);

    if !services.is_empty() {
        header = header.push(quiet(Icon::Play, "Start all", Message::StartAll)).push(quiet(
            Icon::Stop,
            "Stop all",
            Message::StopAll,
        ));
    }

    header = header.push(quiet(Icon::File, "Edit config", Message::EditServices));

    let mut content = Column::new().spacing(26);

    if let Some(error) = &state.config_error {
        content = content.push(
            container(text(format!("config.toml: {error}")).size(12).color(theme::RED))
                .padding(14)
                .width(Fill)
                .style(theme::card),
        );
    }

    if services.is_empty() {
        content = content.push(explainer());
    } else {
        content = content.push(list(state, entrance));

        if services.iter().any(|service| service.state == State::External) {
            content = content.push(
                text("“Port in use” means something outside DevDeck is already listening on that port.")
                    .size(12)
                    .color(theme::AMBER),
            );
        }
    }

    let suggestions = state.suggestions();

    if !suggestions.is_empty() {
        content = content.push(found(suggestions));
    }

    let lines = state.supervisor.log.latest(LOG_SHOWN);

    if !lines.is_empty() {
        let log = Column::with_children(lines.into_iter().rev().map(|line| {
            let tint = match line.level {
                Level::Info => theme::MUTED,
                Level::Warn => theme::AMBER,
                Level::Error => theme::RED,
            };

            row![
                text(clock_time(state.clock, line.at))
                    .size(11)
                    .font(theme::MONO)
                    .color(theme::fade(theme::FAINT, entrance)),
                container(
                    text(line.source)
                        .size(11)
                        .font(theme::MONO)
                        .color(theme::fade(theme::SECONDARY, entrance))
                        .wrapping(Wrapping::None),
                )
                .width(64)
                .clip(true),
                text(line.text)
                    .size(11)
                    .font(theme::MONO)
                    .wrapping(Wrapping::WordOrGlyph)
                    .color(theme::fade(tint, entrance))
                    .width(Fill),
            ]
            .spacing(14)
            .into()
        }))
        .spacing(7);

        content = content.push(
            column![
                caption("Log · newest first"),
                container(log).padding([14, 16]).width(Fill).style(theme::card),
            ]
            .spacing(10),
        );
    }

    column![
        container(header).padding(Padding { top: 26.0, right: 28.0, bottom: 0.0, left: 28.0 }),
        scrollable(container(content).padding(Padding { top: 0.0, right: 28.0, bottom: 24.0, left: 28.0 }))
            .spacing(4)
            .style(theme::scroll)
            .height(Fill),
    ]
    .spacing(26)
    .into()
}

fn explainer<'a>() -> Element<'a, Message> {
    let step = |number: &'a str, title: &'a str, body: &'a str| {
        container(
            column![
                text(number).size(12).font(theme::MONO).color(theme::AMBER),
                text(title).size(14).font(theme::SEMIBOLD).color(theme::INK),
                text(body).size(12).color(theme::MUTED),
            ]
            .spacing(6),
        )
        .padding(14)
        .width(Fill)
        .height(112)
        .style(theme::card)
    };

    row![
        step("1", "Add a command", "Pick one found below, or write your own in Edit config."),
        step("2", "Flip its switch", "It runs in the background. No extra terminal window."),
        step("3", "Watch it here", "Its output and crashes show up on this screen."),
    ]
    .spacing(10)
    .into()
}

fn list(state: &DevDeck, entrance: f32) -> Element<'_, Message> {
    let rows = Column::with_children(state.supervisor.services.iter().enumerate().map(|(index, service)| {
        let reveal = state.reveal(index) * entrance;
        let uptime = if service.state.is_on() {
            elapsed(state.clock.saturating_sub(service.started) / 1000)
        } else {
            String::new()
        };

        let mut line = row![
            switch(state, index),
            container(
                column![
                    text(service.spec.name.as_str())
                        .size(14)
                        .font(theme::MEDIUM)
                        .color(theme::fade(theme::INK, reveal))
                        .wrapping(Wrapping::None),
                    text(service.spec.command.as_str())
                        .size(12)
                        .font(theme::MONO)
                        .color(theme::fade(theme::MUTED, reveal))
                        .wrapping(Wrapping::None),
                ]
                .spacing(3),
            )
            .width(Fill)
            .clip(true),
            column![
                text(service.state.label())
                    .size(12)
                    .font(theme::SEMIBOLD)
                    .color(theme::fade(service.state.tint(), reveal)),
                text(uptime).size(11).font(theme::MONO).color(theme::fade(theme::FAINT, reveal)),
            ]
            .spacing(3)
            .align_x(iced::Right),
        ]
        .spacing(16)
        .align_y(Center);

        if let Some(port) = service.spec.port {
            line = line.push(if matches!(service.state, State::Running | State::External) {
                quiet(Icon::Globe, "Open", Message::OpenPort(port))
            } else {
                container(
                    text(format!(":{port}"))
                        .size(12)
                        .font(theme::MONO)
                        .color(theme::fade(theme::MUTED, reveal)),
                )
                .padding([7, 11])
                .into()
            });
        }

        container(line).padding([12, 14]).into()
    }));

    container(rows).width(Fill).style(theme::card).into()
}

fn found(suggestions: Vec<&ServiceSpec>) -> Element<'_, Message> {
    let hidden = suggestions.len().saturating_sub(SUGGESTIONS_SHOWN);
    let rows = Column::with_children(suggestions.into_iter().take(SUGGESTIONS_SHOWN).map(|spec| {
        container(
            row![
                container(
                    column![
                        text(spec.name.as_str()).size(13).color(theme::INK).wrapping(Wrapping::None),
                        text(format!(
                            "{}  ·  {}",
                            spec.command,
                            spec.directory.components().collect::<std::path::PathBuf>().display()
                        ))
                        .size(11)
                        .font(theme::MONO)
                        .color(theme::MUTED)
                        .wrapping(Wrapping::None),
                    ]
                    .spacing(3),
                )
                .width(Fill)
                .clip(true),
                quiet(Icon::Plus, "Add", Message::AddService(spec.clone())),
            ]
            .spacing(14)
            .align_y(Center),
        )
        .padding([10, 14])
        .into()
    }));

    let mut section = column![
        row![
            text("Found in your projects").size(13).font(theme::SEMIBOLD).color(theme::INK),
            text("adding only saves the command, nothing starts yet").size(12).color(theme::FAINT),
        ]
        .spacing(10),
        container(rows).width(Fill).style(theme::card),
    ]
    .spacing(10);

    if hidden > 0 {
        section =
            section.push(text(format!("{hidden} more appear as you add these")).size(11).color(theme::FAINT));
    }

    section.into()
}

impl State {
    fn tint(self) -> iced::Color {
        match self {
            State::Running => theme::GREEN,
            State::Starting | State::External => theme::AMBER,
            State::Crashed(_) => theme::RED,
            State::Stopped => theme::FAINT,
        }
    }
}
