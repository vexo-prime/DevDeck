use iced::widget::text::Wrapping;
use iced::widget::{Column, Space, button, column, container, row, rule, scrollable, space, text};
use iced::{Center, Element, Fill, Length, Padding};

use crate::app::{DevDeck, Group, Message};
use crate::icon::{Icon, icon};
use crate::model::{Agent, Session, Status, ago};
use crate::theme;
use crate::ui::{caption, dot, primary, quiet, status_dot};

const WIDTH: f32 = 390.0;
const FILES_SHOWN: usize = 8;

pub fn view(state: &DevDeck) -> Element<'_, Message> {
    let open = state.panel.interpolate(0.0, 1.0, state.now);

    let Some(session) = state.shown.as_ref().filter(|_| open > 0.001) else {
        return Space::new().width(0).into();
    };

    let fade = state.swap.interpolate(0.0, 1.0, state.now) * open;

    let head = row![
        status_dot(session.status, state.pulse(), fade),
        text(if session.status == Status::Done { session.summary.as_str() } else { session.status.label() })
            .size(12)
            .font(theme::MEDIUM)
            .color(theme::fade(session.status.tint(), fade)),
        text(format!("· {}", ago(session.updated, state.clock)))
            .size(12)
            .color(theme::fade(theme::MUTED, fade)),
        space::horizontal(),
        quiet(Icon::EyeOff, "Hide", Message::Hide(session.key())),
        button(container(icon(Icon::Close, 14.0, theme::MUTED)).center(Fill))
            .width(26)
            .height(26)
            .padding(0)
            .style(theme::control(false))
            .on_press(Message::Dismiss),
    ]
    .spacing(6)
    .align_y(Center);

    let mut location = session.project();

    if let Some(repo) = state.repo(session) {
        location = format!("{location} / {}", repo.branch);
    }

    let mut identity = row![text(session.agent.name()).size(12).color(theme::fade(theme::SECONDARY, fade))]
        .spacing(6)
        .align_y(Center);

    if !session.model.is_empty() {
        identity = identity.push(text("·").size(12).color(theme::fade(theme::FAINT, fade))).push(
            text(session.model.as_str())
                .size(11)
                .font(theme::MONO)
                .color(theme::fade(theme::MUTED, fade))
                .wrapping(Wrapping::None),
        );
    }

    let title = column![
        text(session.title.as_str()).size(18).font(theme::MEDIUM).color(theme::fade(theme::INK, fade)),
        identity,
        row![
            icon(Icon::Branch, 12.0, theme::fade(theme::MUTED, fade)),
            text(location)
                .size(11)
                .font(theme::MONO)
                .color(theme::fade(theme::MUTED, fade))
                .wrapping(Wrapping::None),
        ]
        .spacing(6)
        .align_y(Center),
    ]
    .spacing(8);

    let content = column![
        head,
        title,
        decision(state, session, fade),
        activity(state, session, fade),
        changes(state, session, fade),
    ]
    .spacing(24);

    let body = column![
        scrollable(container(content).padding(Padding { top: 20.0, right: 22.0, bottom: 12.0, left: 22.0 }))
            .style(theme::scroll)
            .height(Fill),
        rule::horizontal(1).style(theme::divider),
        container(actions(state, session)).padding(Padding {
            top: 14.0,
            right: 22.0,
            bottom: 16.0,
            left: 22.0
        }),
    ]
    .width(Length::Fixed(WIDTH));

    container(row![rule::vertical(1).style(theme::divider), body])
        .width(Length::Fixed(WIDTH * open + 1.0))
        .height(Fill)
        .clip(true)
        .style(theme::panel)
        .into()
}

fn decision<'a>(state: &'a DevDeck, session: &'a Session, fade: f32) -> Element<'a, Message> {
    if state.group(session) != Group::Attention {
        return column![
            caption(if session.status == Status::Running { "Now" } else { "Result" }),
            text(session.summary.as_str()).size(13).color(theme::fade(theme::SECONDARY, fade)),
        ]
        .spacing(8)
        .into();
    }

    let (label, hint) = if session.status == Status::Waiting {
        let hint = if session.agent == Agent::OpenCode {
            "Open the chat below to answer.".to_string()
        } else {
            format!("If the {} window is still open, answer there.", session.agent.name())
        };

        ("The agent is asking you", hint)
    } else {
        ("Something went wrong", "Open the chat to see the details and continue.".to_string())
    };

    let card = column![
        text(label).size(12).font(theme::SEMIBOLD).color(theme::fade(session.status.tint(), fade)),
        text(session.request.as_deref().unwrap_or(&session.summary))
            .size(14)
            .color(theme::fade(theme::INK, fade)),
        text(hint).size(12).color(theme::fade(theme::MUTED, fade)),
    ]
    .spacing(8);

    container(card).padding(14).width(Fill).style(theme::card).into()
}

fn activity<'a>(state: &'a DevDeck, session: &'a Session, fade: f32) -> Element<'a, Message> {
    if session.events.is_empty() {
        return Space::new().height(0).into();
    }

    let last = session.events.len().saturating_sub(1).min(5);

    let items = Column::with_children(session.events.iter().take(6).enumerate().map(|(position, event)| {
        let first = position == 0;
        let rail = column![
            container(dot(theme::fade(if first { event.kind.tint() } else { theme::FAINT }, fade), 7.0))
                .center(14),
            container(Space::new())
                .width(1)
                .height(Fill)
                .style(theme::fill(theme::white(if position == last { 0.0 } else { 0.08 * fade }), 0.5)),
        ]
        .align_x(Center)
        .width(14);

        row![
            rail,
            column![
                text(event.text.as_str())
                    .size(12)
                    .wrapping(Wrapping::WordOrGlyph)
                    .color(theme::fade(if first { theme::INK } else { theme::SECONDARY }, fade)),
                text(format!("{} · {}", event.kind.label(), ago(event.at, state.clock)))
                    .size(11)
                    .color(theme::fade(theme::MUTED, fade)),
            ]
            .spacing(3)
            .padding(Padding { top: 0.0, right: 0.0, bottom: 14.0, left: 0.0 })
            .width(Fill),
        ]
        .spacing(10)
        .into()
    }));

    column![caption("Activity"), items].spacing(12).into()
}

fn changes<'a>(state: &'a DevDeck, session: &'a Session, fade: f32) -> Element<'a, Message> {
    let Some(repo) = state.repo(session) else {
        return Space::new().height(0).into();
    };

    if repo.files.is_empty() {
        return column![
            caption("Repository"),
            text("No uncommitted changes").size(12).color(theme::fade(theme::SECONDARY, fade)),
        ]
        .spacing(8)
        .into();
    }

    let mut files = Column::with_children(repo.files.iter().take(FILES_SHOWN).map(|file| {
        let name = file.path.rsplit('/').next().unwrap_or(&file.path);

        row![
            container(
                text(name)
                    .size(11)
                    .font(theme::MONO)
                    .color(theme::fade(theme::SECONDARY, fade))
                    .wrapping(Wrapping::None),
            )
            .width(Fill)
            .clip(true),
            text(format!("+{}", file.added))
                .size(11)
                .font(theme::MONO)
                .color(theme::fade(theme::GREEN, fade)),
            text(format!("−{}", file.removed))
                .size(11)
                .font(theme::MONO)
                .color(theme::fade(theme::RED, fade)),
        ]
        .spacing(8)
        .into()
    }))
    .spacing(7);

    if repo.files.len() > FILES_SHOWN {
        files = files.push(
            text(format!("and {} more", repo.files.len() - FILES_SHOWN))
                .size(11)
                .color(theme::fade(theme::MUTED, fade)),
        );
    }

    column![
        caption(format!(
            "Uncommitted in repository · {}{} files  +{} −{}",
            repo.files.len(),
            if repo.truncated { "+" } else { "" },
            repo.additions(),
            repo.deletions()
        )),
        files,
    ]
    .spacing(12)
    .into()
}

fn actions<'a>(state: &'a DevDeck, session: &'a Session) -> Element<'a, Message> {
    let in_app = state.claude_app && session.desktop_link().is_some();
    let open = if in_app {
        row![
            primary(state, Icon::Chat, "In Claude app", 190.0, Message::OpenInApp(session.key())),
            quiet(Icon::Terminal, "In terminal", Message::OpenChat(session.key())),
        ]
        .spacing(8)
        .align_y(Center)
        .into()
    } else {
        primary(state, Icon::Chat, "Open chat in terminal", WIDTH - 44.0, Message::OpenChat(session.key()))
    };
    let mut content = column![open].spacing(8);

    if matches!(session.status, Status::Running | Status::Waiting) && session.agent != Agent::OpenCode {
        content = content.push(
            text("If this session is open elsewhere, the terminal starts a second client.")
                .size(11)
                .color(theme::AMBER),
        );
    }

    if session.agent == Agent::OpenCode {
        content = content.push(
            text("The OpenCode app cannot be told to open a specific chat, so this uses its CLI.")
                .size(11)
                .color(theme::MUTED),
        );
    }

    content
        .push(
            row![
                quiet(Icon::Copy, "Copy brief", Message::CopyBrief(session.key())),
                quiet(Icon::Terminal, "Shell", Message::OpenTerminal(session.directory.clone())),
                quiet(Icon::Folder, "Folder", Message::OpenFolder(session.directory.clone())),
            ]
            .spacing(8),
        )
        .into()
}
