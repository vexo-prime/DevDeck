use iced::widget::text::Wrapping;
use iced::widget::{Column, button, column, container, row, scrollable, text, text_input};
use iced::{Center, Element, Fill, Length, Padding};

use crate::app::{DevDeck, Group, LIST, Message, SEARCH};
use crate::icon::{Icon, icon};
use crate::model::{Session, Status, ago};
use crate::theme;
use crate::ui::{kbd, status_dot};

pub fn view(state: &DevDeck) -> Element<'_, Message> {
    let entrance = state.swap.interpolate(0.0, 1.0, state.now);
    let waiting = state.total(Group::Attention);
    let working = state.total(Group::Working);
    let recent = state.total(Group::Finished);

    let headline = match waiting {
        _ if !state.loaded => "Reading sessions…".to_string(),
        0 => "All quiet".to_string(),
        1 => "1 task needs you".to_string(),
        count => format!("{count} tasks need you"),
    };

    let search = container(
        row![
            icon(Icon::Search, 13.0, theme::MUTED),
            text_input("Search", &state.query)
                .id(SEARCH)
                .on_input(Message::Search)
                .on_submit(Message::SearchSubmit)
                .padding(0)
                .size(12)
                .style(theme::plain_input),
            kbd("Ctrl F"),
        ]
        .spacing(8)
        .align_y(Center),
    )
    .padding([6, 10])
    .width(Length::Fixed(220.0))
    .style(theme::card);

    let header = row![
        column![
            text(headline).size(22).font(theme::MEDIUM).color(theme::fade(theme::INK, entrance)),
            text(format!("{working} working · {recent} recent · ↑↓ to browse, Enter to open the chat"))
                .size(12)
                .color(theme::fade(theme::MUTED, entrance)),
        ]
        .spacing(4)
        .width(Fill),
        search,
    ]
    .align_y(Center);

    let visible = state.visible();
    let mut list = Column::new().spacing(22);
    let mut order = 0;

    for group in Group::ALL {
        let members: Vec<&Session> =
            visible.iter().filter(|(of, _)| *of == group).map(|(_, session)| *session).collect();

        if members.is_empty() {
            continue;
        }

        let heading = row![
            text(group.label()).size(13).font(theme::SEMIBOLD).color(theme::INK),
            text(members.len().to_string()).size(12).font(theme::MONO).color(theme::SECONDARY),
            text(group.hint()).size(12).color(theme::FAINT).wrapping(Wrapping::None),
        ]
        .spacing(10)
        .align_y(Center);
        let mut rows = Column::new().spacing(3).push(container(heading).padding(Padding {
            top: 0.0,
            right: 12.0,
            bottom: 6.0,
            left: 12.0,
        }));

        for session in members {
            rows = rows.push(task_row(state, session, state.reveal(order)));
            order += 1;
        }

        list = list.push(rows);
    }

    if visible.is_empty() && state.loaded {
        let (title, hint) = if !state.query.trim().is_empty() {
            ("Nothing matches your search", "Try a project or agent name.")
        } else if state.snapshot.sources.is_empty() {
            ("No agents found", "DevDeck reads local Claude Code, Codex and OpenCode sessions.")
        } else {
            ("No recent sessions", "Start a task in any agent and it will appear here.")
        };

        list = list.push(
            column![text(title).size(13).color(theme::SECONDARY), text(hint).size(12).color(theme::MUTED),]
                .spacing(6)
                .padding([20, 12]),
        );
    }

    let hidden = state.hidden();

    if hidden > 0 {
        list = list.push(
            container(
                button(text(format!("{hidden} hidden · show them again")).size(12))
                    .padding([6, 10])
                    .style(theme::ghost)
                    .on_press(Message::ShowHidden),
            )
            .padding([0, 2]),
        );
    }

    for problem in &state.snapshot.problems {
        list = list.push(container(text(problem.as_str()).size(11).color(theme::RED)).padding([0, 12]));
    }

    column![
        container(header).padding(Padding { top: 26.0, right: 28.0, bottom: 0.0, left: 28.0 }),
        scrollable(container(list).padding(Padding { top: 0.0, right: 16.0, bottom: 24.0, left: 16.0 }))
            .spacing(4)
            .id(LIST)
            .style(theme::scroll)
            .height(Fill),
    ]
    .spacing(26)
    .into()
}

fn task_row<'a>(state: &'a DevDeck, session: &'a Session, reveal: f32) -> Element<'a, Message> {
    let key = session.key();
    let selected = state.selected.as_deref() == Some(key.as_str());
    let quiet = state.group(session) == Group::Finished;
    let title = if quiet { theme::SECONDARY } else { theme::INK };

    let status = match session.status {
        Status::Failed | Status::Waiting if quiet => Status::Done,
        status => status,
    };
    let (word, tint) = match session.status {
        Status::Waiting if !quiet => ("Asks you", theme::AMBER),
        Status::Failed if !quiet => ("Error", theme::RED),
        Status::Failed => ("Error", theme::MUTED),
        Status::Running => ("Working", theme::BLUE),
        Status::Done if session.summary == "Interrupted" => ("Stopped", theme::MUTED),
        Status::Done if session.summary == "No recent activity" => ("Idle", theme::MUTED),
        Status::Waiting | Status::Done => ("Done", theme::GREEN),
    };

    let about = row![
        text(session.project())
            .size(12)
            .color(theme::fade(theme::SECONDARY, reveal))
            .wrapping(Wrapping::None),
        text(session.preview()).size(12).color(theme::fade(theme::MUTED, reveal)).wrapping(Wrapping::None),
    ]
    .spacing(10);

    let description = container(
        column![
            text(session.title.as_str())
                .size(14)
                .font(theme::MEDIUM)
                .color(theme::fade(title, reveal))
                .wrapping(Wrapping::None),
            about,
        ]
        .spacing(4),
    )
    .width(Fill)
    .clip(true);

    let side = column![
        text(word).size(12).font(theme::SEMIBOLD).color(theme::fade(tint, reveal)).wrapping(Wrapping::None),
        text(format!("{} · {}", session.agent.name(), ago(session.updated, state.clock)))
            .size(11)
            .color(theme::fade(theme::MUTED, reveal))
            .wrapping(Wrapping::None),
    ]
    .spacing(4)
    .align_x(iced::Right);

    let content =
        row![status_dot(status, state.pulse(), reveal), description, side].spacing(14).align_y(Center);
    let offset = (1.0 - reveal) * 14.0;

    container(
        button(content)
            .padding([10, 12])
            .width(Fill)
            .style(theme::row(selected))
            .on_press(Message::Select(key)),
    )
    .padding(Padding { top: offset, right: 0.0, bottom: 0.0, left: 0.0 })
    .height(Length::Fixed(60.0))
    .clip(true)
    .into()
}
