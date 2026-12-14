use super::{CELL_HEIGHT, CELL_WIDTH, Session, Size as GridSize, palette};
use crate::ui::{Message, TextTarget};
use alacritty_terminal::{
    grid::{Dimensions, Scroll},
    index::{Column, Direction, Line, Point as CellPoint},
    selection::{Selection, SelectionType},
    term::{TermMode, cell::Flags, color::Colors},
    vte::ansi::{Color as AnsiColor, CursorShape, NamedColor},
};
use iced::{
    Color, Element, Event, Font, Length, Point, Rectangle, Renderer, Size, Theme,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, renderer,
        text::{self, Renderer as _},
        widget::{Tree, tree},
    },
    alignment,
    keyboard::{Key, Modifiers, key::Named},
    mouse,
};

const PADDING: f32 = 8.0;

pub(super) struct Surface<'a> {
    terminal: &'a Session,
    active: bool,
}

#[derive(Default)]
struct State {
    focused: bool,
    dragging: bool,
    reporting: bool,
    modifiers: Modifiers,
    last_cell: Option<CellPoint>,
}

impl<'a> Surface<'a> {
    pub(super) fn view(terminal: &'a Session, active: bool) -> Element<'a, Message> {
        Element::new(Self { terminal, active })
    }

    fn point(&self, bounds: Rectangle, p: Point) -> (CellPoint, Direction) {
        let column = ((p.x - bounds.x - PADDING) / CELL_WIDTH).max(0.0);
        let line = ((p.y - bounds.y - PADDING) / CELL_HEIGHT).max(0.0);
        let terminal = self.terminal.grid.lock();
        let grid = terminal.grid();
        let col = (column as usize).min(grid.columns() - 1);
        let row = (line as usize).min(grid.screen_lines() - 1);
        (
            CellPoint::new(Line(row as i32 - grid.display_offset() as i32), Column(col)),
            if column - col as f32 >= 0.5 {
                Direction::Right
            } else {
                Direction::Left
            },
        )
    }

    fn mouse_report(&self, point: CellPoint, code: u8, release: bool, modifiers: Modifiers) {
        if point.line.0 < 0 {
            return;
        }
        let mode = self.terminal.mode();
        let col = point.column.0 + 1;
        let line = point.line.0 as usize + 1;
        let code = code + 8 * u8::from(modifiers.alt()) + 16 * u8::from(modifiers.control());
        if mode.contains(TermMode::SGR_MOUSE) {
            let suffix = if release { 'm' } else { 'M' };
            self.terminal
                .send(format!("\x1b[<{code};{col};{line}{suffix}").into_bytes());
        } else if col <= 223 && line <= 223 {
            self.terminal.send(vec![
                27,
                b'[',
                b'M',
                32 + if release { 3 } else { code },
                32 + col as u8,
                32 + line as u8,
            ]);
        }
    }

    fn scroll(&self, point: CellPoint, lines: i32, modifiers: Modifiers) {
        let mode = self.terminal.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !modifiers.shift() {
            for _ in 0..lines.unsigned_abs().min(20) {
                self.mouse_report(point, if lines > 0 { 64 } else { 65 }, false, modifiers);
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL)
            && !modifiers.shift()
        {
            let key = if lines > 0 {
                Named::ArrowUp
            } else {
                Named::ArrowDown
            };
            if let Some(bytes) = key_bytes(&Key::Named(key), None, Modifiers::empty(), mode) {
                self.terminal
                    .send(bytes.repeat(lines.unsigned_abs().min(20) as usize));
            }
        } else {
            self.terminal
                .grid
                .lock()
                .scroll_display(Scroll::Delta(lines));
        }
    }
}

impl Widget<Message, Theme, Renderer> for Surface<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State {
            focused: true,
            ..State::default()
        })
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fill)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_mut::<State>();
        let position = cursor.position_over(bounds);
        if let Event::Window(iced::window::Event::RedrawRequested(_)) = event {
            if !self.terminal.exited() {
                self.terminal.resize(GridSize {
                    cols: (((bounds.width - 2.0 * PADDING) / CELL_WIDTH) as u16).clamp(2, 400),
                    rows: (((bounds.height - 2.0 * PADDING) / CELL_HEIGHT) as u16).clamp(1, 160),
                });
            }
            return;
        }

        let mode = self.terminal.mode();
        match event {
            Event::Keyboard(iced::keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
            }
            Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key,
                text,
                modifiers,
                ..
            }) if self.active && state.focused => {
                state.modifiers = *modifiers;
                let shortcut = match key.as_ref() {
                    Key::Character("c" | "C") if modifiers.control() && modifiers.shift() => {
                        Some(Message::TextCopy(TextTarget::Terminal))
                    }
                    Key::Character("v" | "V") if modifiers.control() && modifiers.shift() => {
                        Some(Message::TextPaste(TextTarget::Terminal))
                    }
                    Key::Named(Named::Insert) if modifiers.shift() => {
                        Some(Message::TextPaste(TextTarget::Terminal))
                    }
                    _ => None,
                };
                if let Some(shortcut) = shortcut {
                    shell.publish(shortcut);
                } else if modifiers.shift()
                    && matches!(key.as_ref(), Key::Named(Named::PageUp | Named::PageDown))
                {
                    let scroll = if matches!(key.as_ref(), Key::Named(Named::PageUp)) {
                        Scroll::PageUp
                    } else {
                        Scroll::PageDown
                    };
                    self.terminal.grid.lock().scroll_display(scroll);
                } else if let Some(bytes) = key_bytes(key, text.as_deref(), *modifiers, mode) {
                    self.terminal.input(bytes);
                } else {
                    return;
                }
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if self.active => {
                state.focused = position.is_some();
                if let Some(position) = position {
                    let (point, side) = self.point(bounds, position);
                    state.dragging = true;
                    state.last_cell = Some(point);
                    state.reporting =
                        mode.intersects(TermMode::MOUSE_MODE) && !state.modifiers.shift();
                    if state.reporting {
                        self.mouse_report(point, 0, false, state.modifiers);
                    } else {
                        self.terminal.grid.lock().selection =
                            Some(Selection::new(SelectionType::Simple, point, side));
                    }
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))
                if position.is_some() =>
            {
                state.focused = true;
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.dragging => {
                if state.reporting
                    && let Some(point) = state.last_cell
                {
                    self.mouse_report(point, 0, true, state.modifiers);
                }
                state.dragging = false;
                state.reporting = false;
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if self.active && position.is_some() => {
                let (point, side) = self.point(bounds, position.expect("cursor is over terminal"));
                let can_report = !state.modifiers.shift()
                    && (mode.contains(TermMode::MOUSE_MOTION)
                        || (state.reporting && mode.contains(TermMode::MOUSE_DRAG)));
                if can_report && state.last_cell != Some(point) {
                    self.mouse_report(
                        point,
                        if state.reporting { 32 } else { 35 },
                        false,
                        state.modifiers,
                    );
                } else if state.dragging
                    && !state.reporting
                    && let Some(selection) = &mut self.terminal.grid.lock().selection
                {
                    selection.update(point, side);
                    shell.request_redraw();
                }
                state.last_cell = Some(point);
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta })
                if self.active && position.is_some() =>
            {
                let (point, _) = self.point(bounds, position.expect("cursor is over terminal"));
                let delta = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y * 3.0,
                    mouse::ScrollDelta::Pixels { y, .. } => y / CELL_HEIGHT,
                };
                if delta != 0.0 {
                    self.scroll(
                        point,
                        delta.signum() as i32 * delta.abs().ceil() as i32,
                        state.modifiers,
                    );
                }
                shell.capture_event();
                shell.request_redraw();
            }
            _ => {}
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let origin = Point::new(bounds.x + PADDING, bounds.y + PADDING);
        let focused = tree.state.downcast_ref::<State>().focused;
        let dark = theme.extended_palette().is_dark;
        let tokens = crate::theme::ThemeTokens::new(dark);
        let (cells, bg, surface) = {
            let term = self.terminal.grid.lock();
            let content = term.renderable_content();
            let bg = color(
                AnsiColor::Named(NamedColor::Background),
                content.colors,
                dark,
            );
            let cursor = content.cursor.point;
            let cells = content
                .display_iter
                .map(|entry| {
                    let selected = content
                        .selection
                        .is_some_and(|range| range.contains(entry.point));
                    let is_cursor = entry.point == cursor
                        && content.display_offset == 0
                        && !self.terminal.exited();
                    let flags = entry.cell.flags;
                    let fg = color(entry.cell.fg, content.colors, dark);
                    let cell_bg = color(entry.cell.bg, content.colors, dark);
                    let (mut fg, mut cell_bg) = if flags.contains(Flags::INVERSE) {
                        (cell_bg, fg)
                    } else {
                        (fg, cell_bg)
                    };
                    if selected {
                        cell_bg = tokens.accent;
                        fg = Color::WHITE;
                    }
                    let cursor_shape = if is_cursor && focused {
                        content.cursor.shape
                    } else {
                        CursorShape::Hidden
                    };
                    let cursor_color =
                        color(AnsiColor::Named(NamedColor::Cursor), content.colors, dark);
                    if cursor_shape == CursorShape::Block {
                        fg = bg;
                        cell_bg = cursor_color;
                    }
                    PaintCell {
                        col: entry.point.column.0,
                        row: (entry.point.line.0 + content.display_offset as i32) as usize,
                        glyph: entry.cell.c,
                        combining: entry.cell.zerowidth().map(<[char]>::to_vec),
                        flags,
                        fg,
                        bg: cell_bg,
                        explicit_bg: entry.cell.bg != AnsiColor::Named(NamedColor::Background),
                        cursor: cursor_shape,
                        cursor_color,
                    }
                })
                .collect::<Vec<_>>();
            let surface = if content.colors[NamedColor::Background].is_some() {
                bg
            } else {
                tokens.card
            };
            (cells, bg, surface)
        };
        renderer.with_layer(clip, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: iced::Border {
                        color: tokens.border,
                        width: 1.,
                        radius: 10.into(),
                    },
                    ..Default::default()
                },
                surface,
            );
            for cell in &cells {
                let rect = cell.bounds(origin);
                if cell.bg != bg || cell.explicit_bg {
                    quad(renderer, rect, cell.bg);
                }
                match cell.cursor {
                    CursorShape::Beam => quad(
                        renderer,
                        Rectangle { width: 2.0, ..rect },
                        cell.cursor_color,
                    ),
                    CursorShape::Underline => quad(
                        renderer,
                        Rectangle {
                            y: rect.y + CELL_HEIGHT - 2.0,
                            height: 2.0,
                            ..rect
                        },
                        cell.cursor_color,
                    ),
                    _ => {}
                }
                if cell
                    .flags
                    .intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT)
                {
                    let y = if cell.flags.contains(Flags::STRIKEOUT) {
                        8.0
                    } else {
                        CELL_HEIGHT - 3.0
                    };
                    quad(
                        renderer,
                        Rectangle {
                            y: rect.y + y,
                            height: 1.0,
                            ..rect
                        },
                        cell.fg,
                    );
                }
            }
            let mut index = 0;
            while let Some(cell) = cells.get(index) {
                index += 1;
                if cell.glyph == ' '
                    || cell.flags.intersects(
                        Flags::HIDDEN | Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER,
                    )
                {
                    continue;
                }
                let mut content = String::from(cell.glyph);
                if let Some(extra) = &cell.combining {
                    content.extend(extra);
                }
                while let Some(next) = cells
                    .get(index)
                    .filter(|next| cell.joins(next, content.len()))
                {
                    content.push(next.glyph);
                    index += 1;
                }
                let rect = cell.bounds(origin);
                let mut font = Font::with_name("DejaVu Sans Mono");
                if cell.flags.contains(Flags::BOLD) {
                    font.weight = iced::font::Weight::Bold;
                }
                if cell.flags.contains(Flags::ITALIC) {
                    font.style = iced::font::Style::Italic;
                }
                let fg = if cell.flags.contains(Flags::DIM) {
                    Color { a: 0.65, ..cell.fg }
                } else {
                    cell.fg
                };
                renderer.fill_text(
                    text::Text {
                        content,
                        bounds: Size::new(clip.width, CELL_HEIGHT),
                        size: iced::Pixels(13.0),
                        line_height: text::LineHeight::Absolute(iced::Pixels(CELL_HEIGHT)),
                        font,
                        align_x: text::Alignment::Left,
                        align_y: alignment::Vertical::Top,
                        shaping: text::Shaping::Advanced,
                        wrapping: text::Wrapping::None,
                    },
                    Point::new(rect.x, rect.y),
                    fg,
                    clip,
                );
            }
        });
    }

    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::None
        }
    }
}

struct PaintCell {
    col: usize,
    row: usize,
    glyph: char,
    combining: Option<Vec<char>>,
    flags: Flags,
    fg: Color,
    bg: Color,
    explicit_bg: bool,
    cursor: CursorShape,
    cursor_color: Color,
}

impl PaintCell {
    fn bounds(&self, origin: Point) -> Rectangle {
        Rectangle::new(
            Point::new(
                origin.x + self.col as f32 * CELL_WIDTH,
                origin.y + self.row as f32 * CELL_HEIGHT,
            ),
            Size::new(CELL_WIDTH, CELL_HEIGHT),
        )
    }

    fn joins(&self, next: &Self, bytes: usize) -> bool {
        self.glyph.is_ascii()
            && self.combining.is_none()
            && next.glyph.is_ascii()
            && next.combining.is_none()
            && self.row == next.row
            && self.col + bytes == next.col
            && self.fg == next.fg
            && (self.flags & (Flags::BOLD_ITALIC | Flags::DIM | Flags::HIDDEN))
                == (next.flags & (Flags::BOLD_ITALIC | Flags::DIM | Flags::HIDDEN))
    }
}

fn quad(renderer: &mut Renderer, bounds: Rectangle, color: Color) {
    renderer.fill_quad(
        renderer::Quad {
            bounds,
            ..renderer::Quad::default()
        },
        color,
    );
}

fn color(value: AnsiColor, colors: &Colors, dark: bool) -> Color {
    let rgb = match value {
        AnsiColor::Spec(rgb) => rgb,
        AnsiColor::Named(color) => colors[color].unwrap_or_else(|| palette(color as usize, dark)),
        AnsiColor::Indexed(index) => {
            colors[index as usize].unwrap_or_else(|| palette(index as usize, dark))
        }
    };
    Color::from_rgb8(rgb.r, rgb.g, rgb.b)
}

fn key_bytes(
    key: &Key,
    text: Option<&str>,
    modifiers: Modifiers,
    mode: TermMode,
) -> Option<Vec<u8>> {
    let shift = modifiers.shift();
    let alt = modifiers.alt();
    let ctrl = modifiers.control();
    let parameter = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let mut bytes = match key.as_ref() {
        Key::Named(
            Named::ArrowUp
            | Named::ArrowDown
            | Named::ArrowRight
            | Named::ArrowLeft
            | Named::Home
            | Named::End,
        ) => {
            let final_byte = match key.as_ref() {
                Key::Named(Named::ArrowUp) => 'A',
                Key::Named(Named::ArrowDown) => 'B',
                Key::Named(Named::ArrowRight) => 'C',
                Key::Named(Named::ArrowLeft) => 'D',
                Key::Named(Named::Home) => 'H',
                _ => 'F',
            };
            if parameter > 1 {
                format!("\x1b[1;{parameter}{final_byte}").into_bytes()
            } else {
                vec![
                    27,
                    if mode.contains(TermMode::APP_CURSOR) {
                        b'O'
                    } else {
                        b'['
                    },
                    final_byte as u8,
                ]
            }
        }
        Key::Named(Named::F1 | Named::F2 | Named::F3 | Named::F4) => {
            let final_byte = match key.as_ref() {
                Key::Named(Named::F1) => 'P',
                Key::Named(Named::F2) => 'Q',
                Key::Named(Named::F3) => 'R',
                _ => 'S',
            };
            if parameter == 1 {
                vec![27, b'O', final_byte as u8]
            } else {
                format!("\x1b[1;{parameter}{final_byte}").into_bytes()
            }
        }
        Key::Named(Named::Tab) if shift => b"\x1b[Z".to_vec(),
        Key::Named(Named::Enter) => vec![b'\r'],
        Key::Named(Named::Space) => vec![if ctrl { 0 } else { b' ' }],
        Key::Named(Named::Backspace) => vec![if ctrl { 8 } else { 127 }],
        Key::Named(Named::Escape) => vec![27],
        Key::Named(Named::Tab) => vec![b'\t'],
        Key::Named(named) => {
            let code = match named {
                Named::Insert => 2,
                Named::Delete => 3,
                Named::PageUp => 5,
                Named::PageDown => 6,
                Named::F5 => 15,
                Named::F6 => 17,
                Named::F7 => 18,
                Named::F8 => 19,
                Named::F9 => 20,
                Named::F10 => 21,
                Named::F11 => 23,
                Named::F12 => 24,
                _ => return None,
            };
            if parameter == 1 {
                format!("\x1b[{code}~").into_bytes()
            } else {
                format!("\x1b[{code};{parameter}~").into_bytes()
            }
        }
        Key::Character(key) if ctrl => {
            let [key] = key.as_bytes() else { return None };
            match key.to_ascii_uppercase() {
                b'@'..=b'_' => vec![key.to_ascii_uppercase() & 31],
                b' ' | b'2' => vec![0],
                b'?' => vec![127],
                _ => return None,
            }
        }
        Key::Character(key) => text.unwrap_or(key).as_bytes().to_vec(),
        _ => text?.as_bytes().to_vec(),
    };
    if alt && !bytes.starts_with(&[27, b'[']) && !bytes.starts_with(&[27, b'O']) {
        bytes.insert(0, 27);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwards_named_space_and_control_keys() {
        let key = Key::Named(Named::Space);
        assert_eq!(
            key_bytes(&key, None, Modifiers::empty(), TermMode::NONE),
            Some(vec![b' '])
        );
        assert_eq!(
            key_bytes(&key, None, Modifiers::CTRL, TermMode::NONE),
            Some(vec![0])
        );
        assert_eq!(
            key_bytes(
                &Key::Character("c".into()),
                None,
                Modifiers::CTRL,
                TermMode::NONE
            ),
            Some(vec![3])
        );
    }

    #[test]
    fn uses_focused_program_cursor_key_mode() {
        let key = Key::Named(Named::ArrowUp);
        assert_eq!(
            key_bytes(&key, None, Modifiers::empty(), TermMode::NONE).as_deref(),
            Some(&b"\x1b[A"[..])
        );
        assert_eq!(
            key_bytes(&key, None, Modifiers::empty(), TermMode::APP_CURSOR).as_deref(),
            Some(&b"\x1bOA"[..])
        );
    }
}
