use iced::widget::svg::{self, Handle};
use iced::{Color, Theme};

#[derive(Clone, Copy)]
pub enum Icon {
    PanelLeft,
    PanelRight,
    Plus,
    Agents,
    Settings,
    Back,
    General,
    Appearance,
    Provider,
    Attach,
    Eye,
    Chevron,
    Folder,
    Close,
    Review,
    Terminal,
    Copy,
}
pub fn view<'a>(icon: Icon) -> svg::Svg<'a, Theme> {
    let paths = match icon {
        Icon::PanelLeft => "<rect x='3' y='4' width='18' height='16' rx='2'/><path d='M9 4v16'/>",
        Icon::PanelRight => "<rect x='3' y='4' width='18' height='16' rx='2'/><path d='M15 4v16'/>",
        Icon::Plus => "<path d='M12 5v14M5 12h14'/>",
        Icon::Agents => {
            "<rect x='4' y='6' width='16' height='14' rx='3'/><path d='M12 3v3M8 11h.01M16 11h.01M8 16h8'/>"
        }
        Icon::Settings => {
            "<path d='m10 3-1 3-3 1-3 3v4l3 3 3 1 1 3h4l1-3 3-1 3-3v-4l-3-3-3-1-1-3z'/><circle cx='12' cy='12' r='3'/>"
        }
        Icon::Back => "<path d='m14 6-6 6 6 6'/>",
        Icon::General => {
            "<path d='M4 7h7m4 0h5M4 17h3m4 0h9'/><circle cx='13' cy='7' r='2'/><circle cx='9' cy='17' r='2'/>"
        }
        Icon::Appearance => "<path d='m14 3 7 7-9 9-7-7zM5 12l-2 9 9-2M12 5l7 7'/>",
        Icon::Provider => "<path d='M6 18a4 4 0 0 1-1-8 7 7 0 0 1 13-1 4.5 4.5 0 0 1 0 9z'/>",
        Icon::Attach => "<path d='m8 13 7-7a3 3 0 0 1 4 4L9 20a5 5 0 0 1-7-7L13 2'/>",
        Icon::Eye => {
            "<path d='M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12z'/><circle cx='12' cy='12' r='3'/>"
        }
        Icon::Chevron => "<path d='m7 10 5 5 5-5'/>",
        Icon::Folder => "<path d='M3 6h7l2 2h9v12H3z'/>",
        Icon::Review => {
            "<rect x='4' y='4' width='16' height='16' rx='3'/><path d='m8 12 3 3 6-7'/>"
        }
        Icon::Terminal => {
            "<rect x='3' y='4' width='18' height='16' rx='2'/><path d='m7 9 3 3-3 3m5 1h5'/>"
        }
        Icon::Copy => {
            "<rect x='9' y='9' width='13' height='13' rx='2'/><path d='M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1'/>"
        }
        Icon::Close => "<path d='m6 6 12 12M6 18 18 6'/>",
    };
    let source = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='#c9d1d9' stroke-width='1.5' stroke-linecap='round' stroke-linejoin='round'>{paths}</svg>"
    );
    svg::Svg::new(Handle::from_memory(source.into_bytes()))
        .width(17)
        .height(17)
        .style(|theme: &Theme, _| svg::Style {
            color: Some(if theme.extended_palette().is_dark {
                Color::from_rgb8(201, 209, 217)
            } else {
                Color::from_rgb8(87, 96, 106)
            }),
        })
}
