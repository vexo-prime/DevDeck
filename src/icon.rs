use iced::widget::svg;
use iced::{Color, Element};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Branch,
    Chat,
    Close,
    Copy,
    File,
    EyeOff,
    Folder,
    Globe,
    Logo,
    Plus,
    Minimize,
    Maximize,
    Play,
    Restore,
    Search,
    Stop,
    Terminal,
}

impl Icon {
    fn bytes(self) -> &'static [u8] {
        match self {
            Icon::Branch => include_bytes!("../assets/icons/git-branch.svg"),
            Icon::Chat => include_bytes!("../assets/icons/message-square.svg"),
            Icon::Close => include_bytes!("../assets/icons/x.svg"),
            Icon::Copy | Icon::Restore => include_bytes!("../assets/icons/copy.svg"),
            Icon::File => include_bytes!("../assets/icons/file-pen.svg"),
            Icon::Folder => include_bytes!("../assets/icons/folder.svg"),
            Icon::EyeOff => include_bytes!("../assets/icons/eye-off.svg"),
            Icon::Globe => include_bytes!("../assets/icons/external-link.svg"),
            Icon::Plus => include_bytes!("../assets/icons/plus.svg"),
            Icon::Logo => include_bytes!("../assets/icons/layers.svg"),
            Icon::Minimize => include_bytes!("../assets/icons/minus.svg"),
            Icon::Maximize | Icon::Stop => include_bytes!("../assets/icons/square.svg"),
            Icon::Play => include_bytes!("../assets/icons/play.svg"),
            Icon::Search => include_bytes!("../assets/icons/search.svg"),
            Icon::Terminal => include_bytes!("../assets/icons/terminal.svg"),
        }
    }
}

pub fn icon<'a, Message: 'a>(icon: Icon, size: f32, color: Color) -> Element<'a, Message> {
    svg(svg::Handle::from_memory(icon.bytes()))
        .width(size)
        .height(size)
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}
