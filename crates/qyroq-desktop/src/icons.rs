use iced::widget::svg::{self, Handle};
use iced::{Color, Theme};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    PanelLeft,
    PanelRight,
    Plus,
    Agents,
    Settings,
    Advanced,
    Back,
    ArrowDown,
    General,
    Appearance,
    Provider,
    NavBack,
    NavForward,
    Reload,
    Chat,
    Bookmark,
    Browser,
    CloudSync,
    Plugins,
    Mcp,
    Lsp,
    Automation,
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
    if icon == Icon::Settings {
        static SETTINGS_ICON: std::sync::OnceLock<Handle> = std::sync::OnceLock::new();
        return styled(
            SETTINGS_ICON
                .get_or_init(|| {
                    Handle::from_memory(&include_bytes!("../../../assets/icons8-settings.svg")[..])
                })
                .clone(),
        );
    }
    let paths = match icon {
        Icon::PanelLeft => "<rect x='3' y='4' width='18' height='16' rx='2'/><path d='M9 4v16'/>",
        Icon::PanelRight => "<rect x='3' y='4' width='18' height='16' rx='2'/><path d='M15 4v16'/>",
        Icon::Plus => "<path d='M12 5v14M5 12h14'/>",
        Icon::Agents => {
            "<rect x='4' y='6' width='16' height='14' rx='3'/><path d='M12 3v3M8 11h.01M16 11h.01M8 16h8'/>"
        }
        Icon::Settings => unreachable!(),
        Icon::Advanced => concat!(
            "<path d='m13.4 5.7.8-2-2-1.4-1.6 1-1.3-.4L8.7 1H6.4l-.5 1.9-1.2.6-1.8-.7-1.4 2 1.1 1.6-.4 1.4L.8 8.5l.2 2.4 1.9.4.8 1.2-.5 1.8 2 1.2 1.5-1.2 1.4.2 1 1.5 2.1-.6'/>",
            "<circle cx='7.9' cy='8.4' r='2.7'/><circle cx='17.2' cy='10.6' r='5.6'/>",
            "<path d='m13.2 14.8-5.6 6.9a1 1 0 0 0 1.6 1.2l5.7-7.2'/>"
        ),
        Icon::Automation => "<circle cx='12' cy='12' r='9'/><path d='M12 7v5l3 2'/>",
        Icon::Lsp => "<path d='m8 6-6 6 6 6m8-12 6 6-6 6m-2-13-4 14'/>",
        Icon::Mcp => "<path d='M9 3v5m6-5v5m-8 0h10v3a5 5 0 0 1-10 0V8zm5 8v5'/>",
        Icon::ArrowDown => "<path d='M12 3v17m-7-7 7 7 7-7'/>",
        Icon::Back => "<path d='m14 6-6 6 6 6'/>",
        Icon::General => {
            "<path d='M4 7h7m4 0h5M4 17h3m4 0h9'/><circle cx='13' cy='7' r='2'/><circle cx='9' cy='17' r='2'/>"
        }
        Icon::Appearance => "<path d='m14 3 7 7-9 9-7-7zM5 12l-2 9 9-2M12 5l7 7'/>",
        Icon::NavBack => "<path d='M20 12H4m7-7-7 7 7 7'/>",
        Icon::NavForward => "<path d='M4 12h16m-7-7 7 7-7 7'/>",
        Icon::Reload => "<path d='M20 11a8 8 0 1 0-2 7M20 4v7h-7'/>",
        Icon::Chat => "<path d='M21 11.5a9 9 0 0 1-13 8L3 21l1.5-5A9 9 0 1 1 21 11.5Z'/>",
        Icon::Bookmark => "<path d='M6 4q0-1 1-1h10q1 0 1 1v17l-6-4-6 4Z'/>",
        Icon::Browser => {
            "<circle cx='12' cy='12' r='9'/><ellipse cx='12' cy='12' rx='4' ry='9'/><path d='M3 12h18'/>"
        }
        Icon::Plugins => {
            "<path d='M4 4h6a2.5 2.5 0 1 1 5 0h5v6a2.5 2.5 0 1 0 0 5v5h-6a2.5 2.5 0 1 0-5 0H4v-6a2.5 2.5 0 1 0 0-5z'/>"
        }
        Icon::Provider => {
            "<rect x='3' y='4' width='18' height='7' rx='2'/><rect x='3' y='14' width='18' height='7' rx='2'/><path d='M6 7.5h2M6 17.5h2'/>"
        }
        Icon::CloudSync => "<path d='M6 18a4 4 0 0 1-1-8 7 7 0 0 1 13-1 4.5 4.5 0 0 1 0 9z'/>",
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
    styled(Handle::from_memory(source.into_bytes()))
}
fn styled<'a>(handle: Handle) -> svg::Svg<'a, Theme> {
    svg::Svg::new(handle)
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
