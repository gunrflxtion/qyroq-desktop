mod screen;

use super::{App, Message, TextTarget};
use alacritty_terminal::{
    Term,
    event::{Event, EventListener, WindowSize},
    event_loop::{EventLoop, EventLoopSender, Msg},
    grid::{Dimensions, Scroll},
    index::{Column, Direction, Point},
    selection::{Selection, SelectionType},
    sync::FairMutex,
    term::{Config, Osc52, TermMode},
    tty,
    vte::ansi::{NamedColor, Rgb},
};
use iced::{
    Element, Length, Subscription,
    widget::{button, column, row, text},
};
use std::{
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use tokio::sync::Notify;

const CELL_WIDTH: f32 = 7.826;
const CELL_HEIGHT: f32 = 18.0;

pub(super) struct Session {
    workspace: PathBuf,
    grid: Arc<FairMutex<Term<Listener>>>,
    sender: EventLoopSender,
    listener: Listener,
}

#[derive(Clone)]
struct Listener(Arc<Signals>);

struct Signals {
    id: u64,
    changed: Notify,
    exited: AtomicBool,
    dark: AtomicBool,
    size: Mutex<WindowSize>,
    sender: OnceLock<EventLoopSender>,
}

impl Hash for Listener {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.id.hash(state);
    }
}

#[derive(Clone, Copy)]
struct Size {
    rows: u16,
    cols: u16,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }
    fn screen_lines(&self) -> usize {
        self.rows.into()
    }
    fn columns(&self) -> usize {
        self.cols.into()
    }
}

impl Size {
    fn window(self) -> WindowSize {
        WindowSize {
            num_lines: self.rows,
            num_cols: self.cols,
            cell_width: CELL_WIDTH.round() as u16,
            cell_height: CELL_HEIGHT as u16,
        }
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup | Event::CursorBlinkingChange => self.0.changed.notify_one(),
            Event::PtyWrite(text) => self.reply(text),
            Event::ColorRequest(index, respond) => {
                self.reply(respond(palette(index, self.0.dark.load(Ordering::Relaxed))))
            }
            Event::TextAreaSizeRequest(respond) => {
                if let Ok(size) = self.0.size.lock() {
                    self.reply(respond(*size));
                }
            }
            _ => {}
        }
    }
}

impl Listener {
    fn reply(&self, text: String) {
        if let Some(sender) = self.0.sender.get() {
            let _ = sender.send(Msg::Input(text.into_bytes().into()));
        }
    }
}

fn events(listener: &Listener) -> impl iced::futures::Stream<Item = Message> + use<> {
    let listener = listener.clone();
    iced::futures::stream::unfold(listener, |listener| async move {
        listener.0.changed.notified().await;
        Some((Message::TerminalWake, listener))
    })
}

impl Session {
    pub(super) fn start(workspace: &Path, dark: bool) -> qyroq_core::Result<Self> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let size = Size { rows: 24, cols: 80 };
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let listener = Listener(Arc::new(Signals {
            id,
            changed: Notify::new(),
            exited: AtomicBool::new(false),
            dark: AtomicBool::new(dark),
            size: Mutex::new(size.window()),
            sender: OnceLock::new(),
        }));
        let config = Config {
            scrolling_history: 1500,
            osc52: Osc52::Disabled,
            ..Config::default()
        };
        let grid = Arc::new(FairMutex::new(Term::new(config, &size, listener.clone())));
        let options = tty::Options {
            working_directory: Some(workspace.to_path_buf()),
            drain_on_exit: true,
            env: [
                ("TERM".into(), "xterm-256color".into()),
                ("COLORTERM".into(), "truecolor".into()),
            ]
            .into(),
            ..tty::Options::default()
        };
        let pty = tty::new(&options, size.window(), id)?;
        let event_loop = EventLoop::new(grid.clone(), listener.clone(), pty, true, false)?;
        let sender = event_loop.channel();
        let _ = listener.0.sender.set(sender.clone());
        let worker = event_loop.spawn();
        let done = listener.clone();
        std::thread::spawn(move || {
            let result = worker.join();
            done.0.exited.store(true, Ordering::Release);
            done.0.changed.notify_one();
            drop(result);
        });
        Ok(Self {
            workspace: workspace.into(),
            grid,
            sender,
            listener,
        })
    }

    pub(super) fn subscription(&self) -> Subscription<Message> {
        Subscription::run_with(self.listener.clone(), events)
    }

    pub(super) fn id(&self) -> u64 {
        self.listener.0.id
    }

    pub(super) fn exited(&self) -> bool {
        self.listener.0.exited.load(Ordering::Acquire)
    }

    fn mode(&self) -> TermMode {
        *self.grid.lock().mode()
    }

    fn resize(&self, size: Size) {
        let window = size.window();
        if let Ok(mut previous) = self.listener.0.size.lock() {
            if (previous.num_cols, previous.num_lines) == (window.num_cols, window.num_lines) {
                return;
            }
            *previous = window;
        }
        self.grid.lock().resize(size);
        let _ = self.sender.send(Msg::Resize(window));
    }

    fn send(&self, data: Vec<u8>) {
        if !self.exited() && !data.is_empty() {
            let _ = self.sender.send(Msg::Input(data.into()));
        }
    }

    fn input(&self, data: Vec<u8>) {
        {
            let mut term = self.grid.lock();
            term.selection = None;
            term.scroll_display(Scroll::Bottom);
        }
        self.send(data);
    }

    pub(super) fn paste(&self, text: &str) {
        if self.mode().contains(TermMode::BRACKETED_PASTE) {
            let text = text.replace(['\x1b', '\u{0003}'], "");
            self.input(format!("\x1b[200~{text}\x1b[201~").into_bytes());
        } else {
            self.input(text.replace("\r\n", "\r").replace('\n', "\r").into_bytes());
        }
    }

    pub(super) fn selection(&self) -> Option<String> {
        self.grid.lock().selection_to_string()
    }

    pub(super) fn select_all(&self) {
        let mut term = self.grid.lock();
        let grid = term.grid();
        let mut selection = Selection::new(
            SelectionType::Lines,
            Point::new(grid.topmost_line(), Column(0)),
            Direction::Left,
        );
        selection.update(
            Point::new(grid.bottommost_line(), grid.last_column()),
            Direction::Right,
        );
        term.selection = Some(selection);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.sender.send(Msg::Shutdown);
    }
}

impl App {
    pub(super) fn start_terminal(&mut self) {
        if self
            .terminal
            .as_ref()
            .is_some_and(|terminal| !terminal.exited())
        {
            return;
        }
        match Session::start(&self.workspace, self.dark()) {
            Ok(terminal) => {
                self.terminal = Some(terminal);
                self.terminal_error.clear();
            }
            Err(error) => self.terminal_error = error.to_string(),
        }
    }

    pub(super) fn terminal_panel(&self) -> Element<'_, Message> {
        let mut body = column![self.dialog_header("Terminal")].spacing(12);
        if let Some(terminal) = &self.terminal {
            terminal
                .listener
                .0
                .dark
                .store(self.dark(), Ordering::Relaxed);
            body = body.push(
                text(terminal.workspace.display().to_string())
                    .size(11)
                    .color(self.tokens().secondary),
            );
            body = body.push(self.text_context(
                TextTarget::Terminal,
                screen::Surface::view(terminal, !self.terminal_menu),
            ));
        }
        if self.terminal.as_ref().is_none_or(Session::exited) {
            body = body.push(
                row![
                    text(if self.terminal_error.is_empty() {
                        "Shell exited."
                    } else {
                        &self.terminal_error
                    })
                    .size(12)
                    .width(Length::Fill),
                    button("New shell")
                        .style(crate::theme::outlined)
                        .on_press(Message::Terminal),
                ]
                .spacing(12),
            );
        }
        body.into()
    }
}

fn palette(index: usize, dark: bool) -> Rgb {
    const ANSI: [[u8; 3]; 16] = [
        [29, 34, 42],
        [242, 103, 102],
        [132, 204, 126],
        [230, 192, 106],
        [116, 167, 255],
        [202, 148, 245],
        [105, 206, 218],
        [201, 209, 220],
        [122, 134, 154],
        [255, 151, 145],
        [168, 229, 154],
        [255, 218, 137],
        [163, 194, 255],
        [222, 183, 255],
        [153, 235, 241],
        [247, 250, 255],
    ];
    const LIGHT: [[u8; 3]; 16] = [
        [31, 35, 40],
        [173, 40, 47],
        [24, 104, 52],
        [125, 88, 0],
        [27, 82, 166],
        [119, 55, 155],
        [10, 102, 118],
        [85, 94, 105],
        [94, 103, 115],
        [186, 42, 65],
        [16, 117, 65],
        [145, 96, 5],
        [32, 91, 194],
        [131, 62, 166],
        [0, 110, 128],
        [224, 229, 235],
    ];
    let ansi = if dark { &ANSI } else { &LIGHT };
    let [r, g, b] = match index {
        0..=15 => ansi[index],
        16..=231 => {
            let v = index - 16;
            let component = |n| if n == 0 { 0 } else { (55 + 40 * n) as u8 };
            [component(v / 36), component(v / 6 % 6), component(v % 6)]
        }
        232..=255 => [(8 + 10 * (index - 232)) as u8; 3],
        x if x == NamedColor::Background as usize => {
            if dark {
                [38, 45, 56]
            } else {
                [255, 255, 255]
            }
        }
        259..=266 => ansi[index - 259].map(|v| (u16::from(v) * 2 / 3) as u8),
        _ => {
            if dark {
                [240, 246, 252]
            } else {
                [31, 35, 40]
            }
        }
    };
    Rgb { r, g, b }
}
