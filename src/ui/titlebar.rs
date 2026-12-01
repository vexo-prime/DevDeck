use iced::widget::{Row, button, container, mouse_area, row, space, text};
use iced::{Center, Element, Fill, Length};

use crate::app::{DevDeck, Message, View};
use crate::icon::{Icon, icon};
use crate::theme;

pub fn view(state: &DevDeck) -> Element<'_, Message> {
    let brand = row![
        icon(Icon::Logo, 15.0, theme::INK),
        text("DevDeck").size(12).font(theme::SEMIBOLD),
        text(if state.demo { "demo" } else { "" }).size(11).color(theme::FAINT),
    ]
    .spacing(8)
    .align_y(Center);

    let tabs = Row::with_children(View::ALL.into_iter().map(|view| {
        button(text(view.label()).size(12).font(theme::MEDIUM))
            .padding([4, 12])
            .style(theme::tab(state.view == view))
            .on_press(Message::Show(view))
            .into()
    }))
    .spacing(2);

    let controls = row![
        control(Icon::Minimize, false, Message::Minimize),
        control(if state.maximized { Icon::Restore } else { Icon::Maximize }, false, Message::Maximize),
        control(Icon::Close, true, Message::Exit),
    ]
    .spacing(2);

    let bar = row![
        container(brand).width(Length::Fixed(180.0)).padding([0, 16]),
        space::horizontal(),
        tabs,
        space::horizontal(),
        container(controls).width(Length::Fixed(180.0)).padding([0, 8]).align_x(iced::Right),
    ]
    .height(40)
    .align_y(Center);

    mouse_area(bar).on_press(Message::Drag).on_double_click(Message::Maximize).into()
}

fn control<'a>(glyph: Icon, danger: bool, message: Message) -> Element<'a, Message> {
    let size = if glyph == Icon::Close { 15.0 } else { 12.0 };

    button(container(icon(glyph, size, theme::SECONDARY)).center(Fill))
        .width(34)
        .height(28)
        .padding(0)
        .style(theme::control(danger))
        .on_press(message)
        .into()
}
