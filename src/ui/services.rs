use iced::widget::text::Wrapping;
use iced::widget::{Column, column, container, row, scrollable, text};
use iced::{Center, Element, Fill, Padding};

use crate::app::{DevDeck, Message};
use crate::icon::Icon;
use crate::services::{Level, State};
use crate::theme;
use crate::ui::{caption, clock_time, elapsed, primary, quiet, switch};

const LOG_SHOWN: usize = 60;

pub fn view(state: &DevDeck) -> Element<'_, Message> {
    let entrance = state.swap.interpolate(0.0, 1.0, state.now);
    let services = &state.supervisor.services;
    let running = services.iter().filter(|service| service.state.is_on()).count();

    let subtitle = if services.is_empty() {
        "Nothing configured yet".to_string()
    } else {
        format!("{running} of {} running", services.len())
    };

    let mut header = row![
        column![
            text("Services").size(22).font(theme::MEDIUM).color(theme::fade(theme::INK, entrance)),
            text(subtitle).size(12).color(theme::fade(theme::MUTED, entrance)),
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
        let example = "[[service]]\nname = \"web\"\ncommand = \"npm run dev\"\ndirectory = \"C:/code/my-site\"\nport = 5173";

        content = content.push(
            container(
                column![
                    text("Add the commands you run every day").size(14).font(theme::MEDIUM),
                    text("DevDeck starts and stops them, collects their output and tells you when a port is taken. Only commands from your own config file are ever run.")
                        .size(12)
                        .color(theme::SECONDARY),
                    container(text(example).size(11).font(theme::MONO).color(theme::SECONDARY))
                        .padding(12)
                        .width(Fill)
                        .style(theme::code),
                    primary(state, Icon::File, "Open config", 128.0, Message::EditServices),
                ]
                .spacing(14),
            )
            .padding(20)
            .width(Fill)
            .style(theme::card),
        );
    } else {
        let rows = Column::with_children(services.iter().enumerate().map(|(index, service)| {
            let reveal = state.reveal(index) * entrance;
            let uptime = if service.state.is_on() {
                elapsed(state.clock.saturating_sub(service.started) / 1000)
            } else {
                "—".into()
            };
            let port = service.spec.port.map_or_else(String::new, |port| format!(":{port}"));

            container(
                row![
                    switch(state, index),
                    container(
                        column![
                            text(service.spec.name.as_str()).size(13).color(theme::fade(theme::INK, reveal)),
                            text(service.spec.command.as_str())
                                .size(11)
                                .font(theme::MONO)
                                .color(theme::fade(theme::MUTED, reveal))
                                .wrapping(Wrapping::None),
                        ]
                        .spacing(3),
                    )
                    .width(Fill)
                    .clip(true),
                    text(service.state.label()).size(12).color(theme::fade(service.state.tint(), reveal)),
                    container(
                        text(port).size(12).font(theme::MONO).color(theme::fade(theme::SECONDARY, reveal))
                    )
                    .width(56)
                    .align_x(iced::Right),
                    container(
                        text(uptime)
                            .size(11)
                            .font(theme::MONO)
                            .color(theme::fade(theme::FAINT, reveal))
                            .wrapping(Wrapping::None),
                    )
                    .width(64)
                    .align_x(iced::Right),
                ]
                .spacing(16)
                .align_y(Center),
            )
            .padding([12, 14])
            .into()
        }));

        content = content.push(container(rows).width(Fill).style(theme::card));

        if services.iter().any(|service| service.state == State::External) {
            content = content.push(
                text("“Port in use” means something outside DevDeck is already listening on that port.")
                    .size(11)
                    .color(theme::AMBER),
            );
        }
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
