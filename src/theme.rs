use iced::theme::Palette;
use iced::widget::{button, container, rule, scrollable, text_input};
use iced::{Background, Border, Color, Font, Radians, Shadow, Theme, Vector, color, font, gradient};

pub const BACKGROUND: Color = color!(0x000000);
pub const INPUT: Color = color!(0x0c0c0c);
pub const SELECTED: Color = color!(0x141414);
pub const HOVER: Color = color!(0x181818);

pub const INK: Color = color!(0xededed);
pub const SECONDARY: Color = color!(0xadadad);
pub const MUTED: Color = color!(0x7a7a7a);
pub const FAINT: Color = color!(0x4a4a4a);

pub const BUTTON: Color = color!(0xe5e5e5);
pub const BUTTON_HOVER: Color = color!(0xffffff);
pub const BUTTON_INK: Color = color!(0x141414);
pub const DANGER: Color = color!(0xe5484d);

pub const AMBER: Color = color!(0xf2c46d);
pub const BLUE: Color = color!(0x8ab4ff);
pub const RED: Color = color!(0xff7b72);
pub const GREEN: Color = color!(0x5ed29c);

pub const SANS: Font = Font::with_name("Onest");
pub const MEDIUM: Font = Font { weight: font::Weight::Medium, ..SANS };
pub const SEMIBOLD: Font = Font { weight: font::Weight::Semibold, ..SANS };
pub const MONO: Font = Font::with_name("JetBrains Mono");

pub fn theme() -> Theme {
    Theme::custom(
        "DevDeck",
        Palette {
            background: BACKGROUND,
            text: INK,
            primary: BUTTON,
            success: GREEN,
            warning: AMBER,
            danger: RED,
        },
    )
}

pub fn line() -> Color {
    white(0.07)
}

pub fn white(a: f32) -> Color {
    Color { a, ..Color::WHITE }
}

pub fn fade(color: Color, amount: f32) -> Color {
    Color { a: color.a * amount.clamp(0.0, 1.0), ..color }
}

pub fn mix(from: Color, to: Color, amount: f32) -> Color {
    let t = amount.clamp(0.0, 1.0);

    Color {
        r: from.r + (to.r - from.r) * t,
        g: from.g + (to.g - from.g) * t,
        b: from.b + (to.b - from.b) * t,
        a: from.a + (to.a - from.a) * t,
    }
}

pub fn frame(rounded: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(BACKGROUND.into()),
        border: Border { color: white(0.1), width: 1.0, radius: if rounded { 14.0 } else { 0.0 }.into() },
        text_color: Some(INK),
        ..container::Style::default()
    }
}

pub fn glow(_: &Theme) -> container::Style {
    let glow = gradient::Linear::new(Radians(std::f32::consts::PI))
        .add_stop(0.0, white(0.035))
        .add_stop(0.5, white(0.0));

    container::Style { background: Some(Background::Gradient(glow.into())), ..container::Style::default() }
}

pub fn panel(_: &Theme) -> container::Style {
    container::Style { background: Some(color!(0x050505).into()), ..container::Style::default() }
}

pub fn card(_: &Theme) -> container::Style {
    container::Style {
        background: Some(INPUT.into()),
        border: Border { color: line(), width: 1.0, radius: 10.0.into() },
        ..container::Style::default()
    }
}

pub fn code(_: &Theme) -> container::Style {
    container::Style {
        background: Some(BACKGROUND.into()),
        border: Border { color: line(), width: 1.0, radius: 7.0.into() },
        ..container::Style::default()
    }
}

pub fn chip(_: &Theme) -> container::Style {
    container::Style {
        background: Some(INPUT.into()),
        border: Border { color: line(), width: 1.0, radius: 5.0.into() },
        text_color: Some(MUTED),
        ..container::Style::default()
    }
}

pub fn fill(color: Color, radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(color.into()),
        border: Border::default().rounded(radius),
        ..container::Style::default()
    }
}

pub fn sheen(strength: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let sheen = gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2))
            .add_stop(0.0, white(0.0))
            .add_stop(0.5, white(0.75 * strength))
            .add_stop(1.0, white(0.0));

        container::Style {
            background: Some(Background::Gradient(sheen.into())),
            ..container::Style::default()
        }
    }
}

pub fn divider(_: &Theme) -> rule::Style {
    rule::Style { color: line(), radius: 0.0.into(), fill_mode: rule::FillMode::Full, snap: true }
}

fn flat(background: Option<Color>, text: Color, radius: f32) -> button::Style {
    button::Style {
        background: background.map(Background::Color),
        text_color: text,
        border: Border::default().rounded(radius),
        shadow: Shadow::default(),
        snap: true,
    }
}

fn hovered(status: button::Status) -> bool {
    matches!(status, button::Status::Hovered | button::Status::Pressed)
}

pub fn primary(_: &Theme, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered => BUTTON_HOVER,
        button::Status::Pressed => color!(0xd4d4d4),
        button::Status::Disabled => HOVER,
        button::Status::Active => BUTTON,
    };

    button::Style {
        shadow: Shadow { color: white(0.06), offset: Vector::new(0.0, 0.0), blur_radius: 14.0 },
        ..flat(Some(background), BUTTON_INK, 8.0)
    }
}

pub fn ghost(_: &Theme, status: button::Status) -> button::Style {
    if hovered(status) { flat(Some(HOVER), INK, 8.0) } else { flat(None, SECONDARY, 8.0) }
}

pub fn outline(_: &Theme, status: button::Status) -> button::Style {
    button::Style {
        border: Border {
            color: if hovered(status) { white(0.19) } else { line() },
            width: 1.0,
            radius: 8.0.into(),
        },
        ..flat(Some(if hovered(status) { HOVER } else { BACKGROUND }), INK, 8.0)
    }
}

pub fn bare(_: &Theme, _: button::Status) -> button::Style {
    flat(None, INK, 0.0)
}

pub fn control(danger: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| match (hovered(status), danger) {
        (true, true) => flat(Some(DANGER), Color::WHITE, 7.0),
        (true, false) => flat(Some(HOVER), INK, 7.0),
        (false, _) => flat(None, MUTED, 7.0),
    }
}

pub fn tab(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let text = if active || hovered(status) { INK } else { MUTED };
        let background = if active {
            Some(SELECTED)
        } else if hovered(status) {
            Some(INPUT)
        } else {
            None
        };

        button::Style {
            border: Border {
                color: if active { line() } else { Color::TRANSPARENT },
                width: 1.0,
                radius: 7.0.into(),
            },
            ..flat(background, text, 7.0)
        }
    }
}

pub fn row(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let background = if selected {
            Some(SELECTED)
        } else if hovered(status) {
            Some(color!(0x0e0e0e))
        } else {
            None
        };

        button::Style {
            border: Border {
                color: if selected { line() } else { Color::TRANSPARENT },
                width: 1.0,
                radius: 9.0.into(),
            },
            ..flat(background, INK, 9.0)
        }
    }
}

pub fn plain_input(_: &Theme, _: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: Color::TRANSPARENT.into(),
        border: Border::default(),
        icon: MUTED,
        placeholder: MUTED,
        value: INK,
        selection: fade(BLUE, 0.35),
    }
}

pub fn scroll(_: &Theme, status: scrollable::Status) -> scrollable::Style {
    let active = !matches!(status, scrollable::Status::Active { .. });
    let rail = scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller {
            background: white(if active { 0.16 } else { 0.0 }).into(),
            border: Border::default().rounded(3),
        },
    };

    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
        auto_scroll: scrollable::AutoScroll {
            background: SELECTED.into(),
            border: Border::default().rounded(999),
            shadow: Shadow::default(),
            icon: INK,
        },
    }
}
