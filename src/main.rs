#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod icon;
mod launch;
mod limits;
mod model;
mod platform;
mod services;
mod source;
mod suggest;
mod theme;
mod ui;

use iced::{Color, Size, window};

use app::{DevDeck, Options, View};

fn main() -> iced::Result {
    let options = Options {
        demo: std::env::args().any(|argument| argument == "--demo"),
        view: argument("--view").and_then(|name| View::from_name(&name)),
        select: argument("--select").and_then(|position| position.parse().ok()),
    };

    iced::application(move || DevDeck::boot(options.clone()), DevDeck::update, DevDeck::view)
        .title("DevDeck")
        .theme(DevDeck::theme)
        .style(|_, _| iced::theme::Style { background_color: Color::TRANSPARENT, text_color: theme::INK })
        .subscription(DevDeck::subscription)
        .font(include_bytes!("../assets/fonts/Onest-Regular.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/Onest-Medium.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/Onest-SemiBold.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf").as_slice())
        .default_font(theme::SANS)
        .antialiasing(true)
        .exit_on_close_request(false)
        .window(window::Settings {
            size: Size::new(1080.0, 680.0),
            min_size: Some(Size::new(860.0, 540.0)),
            decorations: false,
            transparent: true,
            exit_on_close_request: false,
            icon: window::icon::from_file_data(include_bytes!("../assets/icon.png"), None).ok(),
            ..window::Settings::default()
        })
        .centered()
        .run()
}

fn argument(name: &str) -> Option<String> {
    std::env::args().skip_while(|argument| argument != name).nth(1)
}
