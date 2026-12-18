//! One read-only editor for an entire reply. Styling is indexed by visible
//! UTF-8 byte ranges so selection can cross lines, list items and code blocks.
use iced::{
    Element, Font, Theme,
    advanced::text::{Highlighter, highlighter::Format},
    font::Weight,
    widget::{
        Space,
        markdown::{self, Bullet, Item, Settings, Text},
    },
};
use std::{cell::RefCell, ops::Range, sync::Arc};

#[derive(Clone, PartialEq)]
pub(super) struct Run {
    font: Font,
    link: Option<String>,
}
type Line = Vec<(Range<usize>, Run)>;
pub(super) type Styles = Arc<Vec<Line>>;

#[derive(Default)]
pub(super) struct Reply {
    pub text: String,
    pub lines: Vec<Line>,
    column: usize,
}

impl Reply {
    pub fn render(source: &str) -> Self {
        let mut reply = Self::default();
        reply.blocks(markdown::Content::parse(source).items(), 0);
        if reply.text.trim().is_empty() {
            reply.text = source.to_owned();
            reply.lines.clear();
        }
        reply
    }

    fn push(&mut self, s: &str, font: Font, link: Option<&String>) {
        if self.lines.is_empty() {
            self.lines.push(vec![]);
        }
        for (i, part) in s.split('\n').enumerate() {
            if i > 0 {
                self.lines.push(vec![]);
                self.column = 0;
            }
            let end = self.column + part.len();
            if end > self.column && (font != Font::default() || link.is_some()) {
                self.lines.last_mut().unwrap().push((
                    self.column..end,
                    Run {
                        font,
                        link: link.cloned(),
                    },
                ));
            }
            self.column = end;
        }
        self.text.push_str(s);
    }

    fn plain(&mut self, s: &str) {
        self.push(s, Font::default(), None)
    }

    fn inline(&mut self, text: &Text, bold: bool) {
        for span in text.spans(Theme::Dark.into()).iter() {
            let mut font = span.font.unwrap_or_default();
            if bold {
                font.weight = Weight::Bold;
            }
            self.push(&span.text, font, span.link.as_ref());
        }
    }

    fn blocks(&mut self, items: &[Item], depth: usize) {
        for (i, item) in items.iter().enumerate() {
            if i > 0 {
                self.plain(if depth == 0 && !matches!(item, Item::List { .. }) {
                    "\n\n"
                } else {
                    "\n"
                });
            }
            match item {
                Item::Paragraph(t) => self.inline(t, false),
                Item::Heading(_, t) => self.inline(t, true),
                Item::CodeBlock { code, .. } => self.push(
                    code.strip_suffix('\n').unwrap_or(code),
                    Font::MONOSPACE,
                    None,
                ),
                Item::List { start, bullets } => {
                    for (j, bullet) in bullets.iter().enumerate() {
                        if j > 0 {
                            self.plain("\n");
                        }
                        self.plain(&"  ".repeat(depth));
                        let items = match bullet {
                            Bullet::Point { items } => {
                                if let Some(n) = start {
                                    self.plain(&format!("{}. ", n.saturating_add(j as u64)));
                                } else {
                                    self.plain("• ");
                                }
                                items
                            }
                            Bullet::Task { items, done } => {
                                self.plain(if *done { "☑ " } else { "☐ " });
                                items
                            }
                        };
                        self.blocks(items, depth + 1);
                    }
                }
                Item::Image { alt, title, .. } => {
                    self.inline(alt, false);
                    if alt.spans(Theme::Dark.into()).is_empty() {
                        self.plain(title);
                    }
                }
                Item::Quote(items) => {
                    self.plain("│ ");
                    self.blocks(items, depth + 1);
                }
                Item::Rule => self.plain("────────"),
                Item::Table { columns, rows } => {
                    // Iced exposes table cell contents through its Viewer.
                    let cells = Cells(RefCell::new(Vec::new()));
                    let _: Element<'_, ()> = markdown::table(
                        &cells,
                        Settings::with_text_size(14, Theme::Dark),
                        columns,
                        rows,
                    );
                    for (j, t) in cells.0.into_inner().iter().enumerate() {
                        if j > 0 {
                            self.plain(if j % columns.len().max(1) == 0 {
                                "\n"
                            } else {
                                "  │  "
                            });
                        }
                        self.inline(t, j < columns.len());
                    }
                }
            }
        }
    }
}

struct Cells(RefCell<Vec<Text>>);
impl<'a> markdown::Viewer<'a, ()> for Cells {
    fn on_link_click(_: String) {}
    fn paragraph(&self, _: Settings, text: &Text) -> Element<'a, ()> {
        self.0.borrow_mut().push(text.clone());
        Space::new().into()
    }
}

pub(super) struct Highlight {
    styles: Styles,
    line: usize,
}
impl Highlighter for Highlight {
    type Settings = Styles;
    type Highlight = Run;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, Run)>;
    fn new(styles: &Styles) -> Self {
        Self {
            styles: styles.clone(),
            line: 0,
        }
    }
    fn update(&mut self, styles: &Styles) {
        *self = Self::new(styles);
    }
    fn change_line(&mut self, line: usize) {
        self.line = line;
    }
    fn current_line(&self) -> usize {
        self.line
    }
    fn highlight_line(&mut self, _: &str) -> Self::Iterator<'_> {
        let line = self.line;
        self.line += 1;
        self.styles
            .get(line)
            .cloned()
            .unwrap_or_default()
            .into_iter()
    }
}
pub(super) fn format(run: &Run, theme: &Theme) -> Format<Font> {
    Format {
        font: Some(run.font),
        color: run.link.as_ref().map(|_| theme.palette().primary),
    }
}
pub(super) fn link(styles: &Styles, line: usize, column: usize) -> Option<String> {
    styles
        .get(line)?
        .iter()
        .find(|(range, _)| range.contains(&column))?
        .1
        .link
        .clone()
}
#[test]
fn rich_reply() {
    let r = Reply::render(
        "## **Hasil**\n\n- **café** [situs](https://example.org)\n- `ok`\n\n```rust\nlet x = 2 * 3;\n```",
    );
    assert_eq!(r.text, "Hasil\n• café situs\n• ok\n\nlet x = 2 * 3;");
    assert!(link(&Arc::new(r.lines), 1, "• café ".len()).is_some());
    let table = Reply::render("|A|B|\n|---|---|\n|1|2|");
    assert_eq!(table.text, "A  │  B\n1  │  2");
}
