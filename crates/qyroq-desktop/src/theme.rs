use iced::{
    Background, Border, Color, Theme,
    widget::{button, container, pick_list, text_editor, text_input},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}
impl std::fmt::Display for ThemeMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
#[derive(Clone, Copy)]
pub struct ThemeTokens {
    pub base: Color,
    pub title: Color,
    pub sidebar: Color,
    pub canvas: Color,
    pub card: Color,
    pub inset: Color,
    pub border: Color,
    pub text: Color,
    pub secondary: Color,
    pub muted: Color,
    pub accent: Color,
}
fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color::from_rgba(r as f32 / 255., g as f32 / 255., b as f32 / 255., a)
}
impl ThemeTokens {
    pub fn new(dark: bool) -> Self {
        Self {
            base: if dark {
                rgba(18, 22, 28, 0.72)
            } else {
                rgba(246, 248, 250, 0.78)
            },
            title: if dark {
                rgba(24, 29, 36, 0.65)
            } else {
                rgba(238, 241, 245, 0.72)
            },
            sidebar: if dark {
                rgba(22, 27, 34, 0.55)
            } else {
                rgba(238, 241, 245, 0.65)
            },
            canvas: if dark {
                rgba(15, 19, 24, 0.40)
            } else {
                rgba(255, 255, 255, 0.45)
            },
            card: if dark {
                rgba(38, 45, 56, 0.55)
            } else {
                rgba(255, 255, 255, 0.72)
            },
            inset: if dark {
                rgba(13, 17, 23, 0.75)
            } else {
                rgba(241, 245, 249, 0.85)
            },
            border: if dark {
                rgba(255, 255, 255, 0.10)
            } else {
                rgba(31, 35, 40, 0.12)
            },
            text: if dark {
                Color::from_rgb8(240, 246, 252)
            } else {
                Color::from_rgb8(31, 35, 40)
            },
            secondary: if dark {
                Color::from_rgb8(201, 209, 217)
            } else {
                Color::from_rgb8(87, 96, 106)
            },
            muted: Color::from_rgb8(139, 148, 158),
            accent: Color::from_rgb8(37, 99, 235),
        }
    }
    pub fn for_theme(theme: &Theme) -> Self {
        Self::new(theme.extended_palette().is_dark)
    }
}
pub fn panel(theme: &Theme) -> container::Style {
    let t = ThemeTokens::for_theme(theme);
    container::Style {
        background: Some(t.card.into()),
        text_color: Some(t.text),
        border: Border {
            color: t.border,
            width: 1.,
            radius: 10.into(),
        },
        ..Default::default()
    }
}
pub fn primary(theme: &Theme, status: button::Status) -> button::Style {
    let mut style = button::primary(theme, status);
    style.background = Some(Background::Color(match status {
        button::Status::Hovered => Color::from_rgb8(59, 130, 246),
        button::Status::Pressed => Color::from_rgb8(29, 78, 216),
        _ => Color::from_rgb8(37, 99, 235),
    }));
    style.text_color = Color::WHITE;
    style.border.radius = 7.into();
    if status == button::Status::Disabled {
        style.background = Some(Color::from_rgba(0.15, 0.23, 0.36, 0.4).into());
    }
    style
}
pub fn quiet(theme: &Theme, status: button::Status) -> button::Style {
    let t = ThemeTokens::for_theme(theme);
    button::Style {
        background: if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            Some(t.card.into())
        } else {
            None
        },
        text_color: t.secondary,
        border: Border {
            radius: 6.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}
pub fn selected(theme: &Theme, status: button::Status) -> button::Style {
    let t = ThemeTokens::for_theme(theme);
    let mut s = quiet(theme, status);
    s.background = Some(Color::from_rgba(0.22, 0.55, 0.99, 0.12).into());
    s.border = Border {
        color: Color::from_rgb8(59, 130, 246),
        width: 1.,
        radius: 6.into(),
    };
    s.text_color = t.text;
    s
}
pub fn pick_list_style(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let t = ThemeTokens::for_theme(theme);
    pick_list::Style {
        text_color: t.text,
        placeholder_color: t.muted,
        handle_color: t.secondary,
        background: t.card.into(),
        border: Border {
            color: if matches!(status, pick_list::Status::Opened { .. }) {
                t.accent
            } else {
                t.border
            },
            width: 1.,
            radius: 7.into(),
        },
    }
}
pub fn input(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let t = ThemeTokens::for_theme(theme);
    let mut s = text_input::default(theme, status);
    s.background = t.card.into();
    s.border = Border {
        color: if matches!(status, text_input::Status::Focused { .. }) {
            t.accent
        } else {
            t.border
        },
        width: 1.,
        radius: 7.into(),
    };
    s.value = t.text;
    s.placeholder = t.muted;
    s
}
pub fn editor(theme: &Theme, status: text_editor::Status) -> text_editor::Style {
    let t = ThemeTokens::for_theme(theme);
    let mut s = text_editor::default(theme, status);
    s.background = Color::TRANSPARENT.into();
    s.border = Border::default();
    s.value = t.text;
    s.placeholder = t.muted;
    s
}

pub fn outlined(theme: &Theme, status: button::Status) -> button::Style {
    let t = ThemeTokens::for_theme(theme);
    let mut s = quiet(theme, status);
    s.background = Some(t.card.into());
    s.border = Border {
        color: t.border,
        width: 1.,
        radius: 7.into(),
    };
    s
}
pub fn send(theme: &Theme, status: button::Status) -> button::Style {
    let mut s = primary(theme, status);
    s.background = Some(Color::from_rgb8(108, 207, 245).into());
    s.text_color = Color::from_rgb8(10, 35, 46);
    if status == button::Status::Hovered {
        s.background = Some(Color::from_rgb8(145, 223, 251).into());
    }
    s
}
