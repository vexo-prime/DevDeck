use iced::widget::text::Wrapping;
use iced::widget::{Column, button, column, container, row, scrollable, text, text_input};
use iced::{Center, Element, Fill, Length, Padding};

use crate::app::{DevDeck, Group, Message, SEARCH};
use crate::icon::{Icon, icon};
use crate::model::{Session, Status, ago};
use crate::theme;
use crate::ui::{caption, kbd, status_dot};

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
                .padding(0)
                .size(12)
                .style(theme::plain_input),
            kbd("Ctrl K"),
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
            text(format!("{working} working · {recent} in the last 48 hours"))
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

        let mut rows = Column::new().spacing(2).push(container(caption(group.label())).padding(Padding {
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

    for problem in &state.snapshot.problems {
        list = list.push(container(text(problem.as_str()).size(11).color(theme::RED)).padding([0, 12]));
    }

    column![
        container(header).padding(Padding { top: 26.0, right: 28.0, bottom: 0.0, left: 28.0 }),
        scrollable(container(list).padding(Padding { top: 0.0, right: 16.0, bottom: 24.0, left: 16.0 }))
            .spacing(4)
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
    let narrow = state.selected.is_some();

    let status = match session.status {
        Status::Failed | Status::Waiting if quiet => Status::Done,
        status => status,
    };

    let mut content = row![
        status_dot(status, state.pulse(), if quiet { reveal * 0.5 } else { reveal }),
        container(
            text(session.title.as_str()).size(13).color(theme::fade(title, reveal)).wrapping(Wrapping::None),
        )
        .width(Fill)
        .clip(true),
    ]
    .spacing(12)
    .align_y(Center);

    if !narrow {
        content = content.push(
            text(session.project())
                .size(12)
                .color(theme::fade(theme::FAINT, reveal))
                .wrapping(Wrapping::None),
        );
    }

    let content = content
        .push(
            text(session.agent.name())
                .size(12)
                .color(theme::fade(theme::MUTED, reveal))
                .wrapping(Wrapping::None),
        )
        .push(
            container(
                text(ago(session.updated, state.clock))
                    .size(11)
                    .font(theme::MONO)
                    .color(theme::fade(theme::FAINT, reveal))
                    .wrapping(Wrapping::None),
            )
            .width(72)
            .align_x(iced::Right),
        );

    let offset = (1.0 - reveal) * 14.0;

    container(
        button(content)
            .padding([10, 12])
            .width(Fill)
            .style(theme::row(selected))
            .on_press(Message::Select(key)),
    )
    .padding(Padding { top: offset, right: 0.0, bottom: 0.0, left: 0.0 })
    .height(Length::Fixed(44.0))
    .clip(true)
    .into()
}
