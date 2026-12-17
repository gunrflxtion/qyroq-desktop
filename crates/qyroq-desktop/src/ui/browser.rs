use super::{App, Message};
use crate::theme;
use iced::{
    Element, Task,
    widget::{button, column, row, text, text_input},
};
use qyroq_core::{
    integrations::{Browser, BrowserSession},
    tools::Call,
};
use serde_json::json;
use std::time::Duration;

use qyroq_core::browser_profile::{self, Data};

#[derive(Debug, Default)]
pub(super) struct Selection {
    data: Data,
    query: String,
    excluded: std::collections::BTreeSet<String>,
}
impl Selection {
    fn visible(&self) -> impl Iterator<Item = &String> {
        self.data
            .sites
            .iter()
            .filter(|site| site.contains(&self.query))
    }
    fn select(&mut self, site: String, on: bool) {
        if on {
            self.excluded.remove(&site);
        } else if self.data.sites.contains(&site) {
            self.excluded.insert(site);
        }
    }
    fn select_visible(&mut self, on: bool) {
        for site in self.visible().cloned().collect::<Vec<_>>() {
            self.select(site, on);
        }
    }
    fn selected(&self) -> Data {
        Data {
            sites: self
                .data
                .sites
                .difference(&self.excluded)
                .cloned()
                .collect(),
            extensions: self.data.extensions.clone(),
        }
    }
}
#[derive(Debug, Clone)]
pub struct Preview {
    pub text: String,
    links: Vec<(String, String)>,
    image: Option<std::sync::Arc<str>>,
}

impl Preview {
    pub fn new(text: String, jpeg: Option<String>) -> Self {
        let image = jpeg.map(Into::into);
        Self {
            text,
            image,
            links: vec![],
        }
    }
}

#[derive(Debug, Clone)]
pub enum Action {
    Local,
    SignIn,
    SignInEnded(i64, Result<(), String>),
    Pick,
    Picked(i64, Result<Option<Data>, String>),
    Apply,
    Cancel,
    Clear,
    Advanced,
    Search(String),
    Select(String, bool),
    SelectVisible(bool),
    Pair,
    Paired(i64, Result<(u64, String), String>),
    Disconnect,
    CheckTab,
    CheckedTab(i64, u64, Result<String, String>),
    Open,
    Details,
    Address(String),
    AddressMenu,
    CopyAddress,
    PasteAddress,
    Pasted(i64, Option<String>),
    Notice(&'static str),
    Go,
    Bookmark,
    History(usize),
    Use(BrowserSession),
    FirefoxPort(String),
    UseFirefox,
    Checked(i64, BrowserSession, Result<(), String>),
    Read(String),
    Move(f32, f32),
    Press,
    Leave,
    Gesture(Option<(f32, f32)>),
    Updated(i64, u64, Result<(String, Preview), String>),
    Page(i64, u64, Preview),
    Close,
}

type Engine = std::sync::Arc<tokio::sync::Mutex<Option<Browser>>>;
#[derive(Default)]
pub(super) struct Tab {
    details: bool,
    pub active: bool,
    pub agent: bool,
    pub address: String,
    history: Vec<String>,
    index: usize,
    pub(super) bookmarks: Vec<String>,
    address_menu: bool,
    notice: Option<&'static str>,
    engine: Engine,
    cursor: Option<(f32, f32)>,
    pressed: Option<(f32, f32)>,
    pending: Option<(f32, f32)>,
}
impl Tab {
    pub(super) fn adopt(&mut self, browser: Browser, url: String) {
        let bookmarks = std::mem::take(&mut self.bookmarks);
        *self = Self {
            bookmarks,
            ..Self::default()
        };
        self.engine = std::sync::Arc::new(tokio::sync::Mutex::new(Some(browser)));
        self.visit(url);
    }
    fn visit(&mut self, url: String) {
        if self.history.get(self.index) != Some(&url) {
            self.history.truncate(self.index + 1);
            self.history.push(url.clone());
            if self.history.len() > 64 {
                self.history.remove(0);
            }
            self.index = self.history.len() - 1;
        }
        self.notice = None;
        self.address = url;
        self.agent = false;
        self.active = true;
        self.details = false;
    }
}
async fn read_page(
    session: BrowserSession,
    url: String,
    engine: Engine,
    viewport: (u32, u32),
) -> qyroq_core::Result<Preview> {
    let mut slot = engine.lock().await;
    let mut browser = match slot.take() {
        Some(browser) => browser,
        None => Browser::open(session, true).await?,
    };
    let result = async {
        browser.fit_viewport(viewport.0, viewport.1).await?;
        let root = std::path::Path::new(".");
        let title = browser
            .execute(
                &Call {
                    name: "browser.navigate".into(),
                    arguments: json!({"url":url}),
                },
                root,
            )
            .await?;
        let image = browser.preview_jpeg().await;
        let body = browser
            .execute(
                &Call {
                    name: "browser.text".into(),
                    arguments: json!({}),
                },
                root,
            )
            .await
            .unwrap_or(title);
        let mut page = Preview::new(body, image);
        page.links = browser.page_links().await;
        Ok(page)
    }
    .await;
    if session == BrowserSession::Temporary {
        *slot = Some(browser)
    } else {
        browser.disconnect().await
    }
    result
}

impl App {
    pub(super) fn browser_panel(&self) -> Element<'_, Message> {
        use iced::{
            Length,
            widget::{container, scrollable, svg},
        };
        let web = &self.web;
        let ready = !self.page_loading && self.tasks.is_empty() && !self.browser_connecting;
        let current = web.history.get(web.index);
        use crate::icons::{self, Icon};
        let nav = |icon: Icon, index: Option<usize>, reason| {
            let action = if !ready {
                Action::Notice("Tunggu proses aktif selesai.")
            } else if let Some(i) = index.filter(|i| *i < web.history.len()) {
                Action::History(i)
            } else {
                Action::Notice(reason)
            };
            button(icons::view(icon).width(16).height(16))
                .style(theme::quiet)
                .on_press(Message::Browser(action))
        };
        let bar = row![
            nav(
                Icon::NavBack,
                web.index.checked_sub(1),
                "Tidak ada halaman sebelumnya."
            ),
            nav(
                Icon::NavForward,
                Some(web.index + 1),
                "Tidak ada halaman berikutnya."
            ),
            nav(
                Icon::Reload,
                (!web.agent).then_some(web.index),
                "Buka halaman terlebih dahulu."
            ),
            container(
                row![
                    button(icons::view(Icon::Browser).width(13).height(13))
                        .padding([3, 6])
                        .style(theme::quiet)
                        .on_press(Message::Browser(Action::Details)),
                    iced::widget::mouse_area(
                        text_input("Enter URL", &web.address)
                            .size(13)
                            .padding(4)
                            .style(|t, state| {
                                let mut style = theme::input(t, state);
                                style.border.width = 0.;
                                style.background = iced::Color::TRANSPARENT.into();
                                style
                            })
                            .on_input(|v| Message::Browser(Action::Address(v)))
                            .on_submit(Message::Browser(Action::Go))
                    )
                    .on_right_press(Message::Browser(Action::AddressMenu)),
                ]
                .align_y(iced::alignment::Vertical::Center)
            )
            .width(Length::Fill)
            .style(|t| {
                let mut style = theme::panel(t);
                style.border.radius = 6.into();
                style
            }),
            button(
                crate::icons::view(crate::icons::Icon::Bookmark)
                    .width(17)
                    .height(17)
            )
            .style(if current.is_some_and(|u| web.bookmarks.contains(u)) {
                theme::selected
            } else {
                theme::quiet
            })
            .on_press(Message::Browser(Action::Bookmark))
        ]
        .spacing(2)
        .padding([6, 8])
        .align_y(iced::alignment::Vertical::Center);
        let mut frame = None;
        let mut content = column![].spacing(10).width(Length::Fill);
        if let Some((id, page)) = &self.browser_preview
            && *id == self.session
        {
            if let Some(image) = &page.image {
                let interactive = !web.agent && self.browser_session == BrowserSession::Temporary;
                frame = Some(iced::widget::responsive(move |size| {
                    let w = size.width.round().max(1.) as u32;
                    let h = size.height.round().max(1.) as u32;
                    let source = format!(
                        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{w}" height="{h}"><image preserveAspectRatio="none" width="{w}" height="{h}" xlink:href="data:image/jpeg;base64,{image}"/></svg>"#
                    );
                    let picture = svg(iced::widget::svg::Handle::from_memory(source.into_bytes()))
                        .width(Length::Fill)
                        .height(Length::Fill);
                    if !interactive {
                        return picture.into();
                    }
                    iced::widget::mouse_area(picture)
                        .on_move(move |p| {
                            Message::Browser(Action::Move(p.x / size.width, p.y / size.height))
                        })
                        .on_exit(Message::Browser(Action::Leave))
                        .on_press(Message::Browser(Action::Press))
                        .on_release(Message::Browser(Action::Gesture(None)))
                        .on_scroll(|delta| {
                            use iced::mouse::ScrollDelta;
                            let d = match delta {
                                ScrollDelta::Lines { x, y } => (-x * 80., -y * 80.),
                                ScrollDelta::Pixels { x, y } => (-x, -y),
                            };
                            Message::Browser(Action::Gesture(Some(d)))
                        })
                        .into()
                }));
            }
            for (label, url) in &page.links {
                content = content.push(
                    button(text(label).size(13))
                        .style(theme::quiet)
                        .on_press_maybe(ready.then(|| Message::Browser(Action::Read(url.clone())))),
                );
            }
            content = content.push(text(&page.text).size(13));
        } else {
            content = content.push(text("Enter a website address above to start browsing."));
        }
        for url in &web.bookmarks {
            content = content.push(
                button(text(format!("★ {url}")).size(12))
                    .style(theme::quiet)
                    .on_press_maybe(ready.then(|| Message::Browser(Action::Read(url.clone())))),
            );
        }
        for site in self.local_data.sites.iter() {
            content = content.push(
                button(text(site).size(12))
                    .style(theme::quiet)
                    .on_press_maybe(ready.then(|| Message::Browser(Action::Read(site.clone())))),
            );
        }
        let main: Element<'_, Message> = match frame {
            Some(image) if !web.details => image.into(),
            _ => scrollable(container(content).padding(14).width(Length::Fill))
                .height(Length::Fill)
                .into(),
        };
        container(
            container(column![
                bar,
                web.address_menu.then(|| row![
                    button("Copy").on_press(Message::Browser(Action::CopyAddress)),
                    button("Paste").on_press(Message::Browser(Action::PasteAddress))
                ]
                .spacing(6)),
                web.notice.map(|notice| text(notice).size(12)),
                main
            ])
            .style(theme::panel)
            .clip(true)
            .height(Length::Fill)
            .width(Length::Fill),
        )
        .padding([0, 18])
        .height(Length::Fill)
        .width(Length::Fill)
        .into()
    }
    pub(super) fn browser_settings<'a>(&'a self) -> Element<'a, Message> {
        if self.session == 0 {
            return text("Select New Agent first.").into();
        }
        let available = self.tasks.is_empty() && !self.browser_connecting && !self.page_loading;
        let entry = |label: &'static str, action| {
            button(label)
                .style(theme::outlined)
                .on_press_maybe(available.then_some(Message::Browser(action)))
        };
        use iced::{
            Center, Fill,
            widget::{container, rule, space},
        };
        let t = self.tokens();
        let mut panel = column![].spacing(16);
        if !self.browser_status.is_empty() {
            panel = panel.push(text(&self.browser_status).size(14).color(t.secondary));
        }
        if self.confirm_clear {
            return panel
                .push(text("Delete this agent’s profile?").size(19))
                .push(text(
                    "Saved sign-ins, site data and the imported list will be permanently deleted.",
                ))
                .push(
                    row![
                        entry("Cancel", Action::Cancel),
                        entry("Delete profile", Action::Clear)
                    ]
                    .spacing(12),
                )
                .into();
        }
        if let Some(selection) = &self.pending_data {
            let count = selection.data.sites.len() - selection.excluded.len();
            let total = selection.data.sites.len();
            let mut list = column![].spacing(14);
            for site in selection.visible() {
                let value = site.clone();
                list = list.push(
                    iced::widget::checkbox(!selection.excluded.contains(site))
                        .label(site.as_str())
                        .on_toggle(move |on| Message::Browser(Action::Select(value.clone(), on))),
                );
            }
            if selection.visible().next().is_none() {
                list = list.push(text("No matching sites").color(t.secondary));
            }
            let filtered = !selection.query.is_empty();
            let choose = |label: &'static str, on| {
                button(text(label).size(14))
                    .style(theme::quiet)
                    .on_press(Message::Browser(Action::SelectVisible(on)))
            };
            let ids = selection.data.extensions.len();
            panel = panel
                .push(text("Import sites").size(20))
                .push(
                    text("Replaces the saved list. Sign-ins stay in your browser.")
                        .size(14)
                        .color(t.secondary),
                )
                .push(
                    text_input("Search sites", &selection.query)
                        .padding(11)
                        .style(theme::input)
                        .on_input(|q| Message::Browser(Action::Search(q))),
                )
                .push(
                    row![
                        text(format!("{count} of {total} selected")).size(14),
                        space::horizontal(),
                        choose(
                            if filtered {
                                "Select matches"
                            } else {
                                "Select all"
                            },
                            true
                        ),
                        choose(
                            if filtered {
                                "Clear matches"
                            } else {
                                "Select none"
                            },
                            false
                        )
                    ]
                    .align_y(Center)
                    .spacing(8),
                )
                .push(
                    container(iced::widget::scrollable(list).height(220))
                        .width(Fill)
                        .padding(16)
                        .style(theme::panel),
                );
            if ids > 0 {
                panel =
                    panel.push(text(format!("{ids} extension IDs included · Disabled")).size(14));
            }
            return panel
                .push(
                    row![
                        space::horizontal(),
                        entry("Cancel", Action::Cancel),
                        button("Import selected")
                            .style(theme::primary)
                            .on_press_maybe(
                                (available && (count > 0 || ids > 0))
                                    .then_some(Message::Browser(Action::Apply))
                            )
                    ]
                    .spacing(10),
                )
                .into();
        }
        let item = |name: &'static str, desc: &'static str, control: Element<'a, Message>| {
            container(
                row![
                    column![text(name).size(16), text(desc).size(14).color(t.secondary)]
                        .spacing(5)
                        .width(Fill),
                    control
                ]
                .align_y(Center)
                .spacing(12),
            )
            .padding(18)
        };
        let mode = |active: bool, label: &'static str, action| -> Element<'a, Message> {
            if active {
                text("●  Active").color(t.accent).size(14).into()
            } else {
                entry(label, action).into()
            }
        };
        let shared = matches!(self.browser_session, BrowserSession::Shared(_));
        let saved = matches!(self.browser_session, BrowserSession::Persistent(_));
        let temporary = self.browser_session == BrowserSession::Temporary;
        let external = !temporary && !shared && !saved;
        let modes = column![
            item(
                "Private session",
                "Start fresh without saving logins.",
                mode(
                    temporary,
                    "Use private",
                    Action::Use(BrowserSession::Temporary)
                )
            ),
            rule::horizontal(1),
            item(
                "Qyroq profile",
                "Keep sign-ins for this agent.",
                row![
                    mode(saved, "Use profile", Action::Local),
                    entry("Sign in", Action::SignIn)
                ]
                .spacing(12)
                .align_y(Center)
                .into()
            ),
            rule::horizontal(1),
            item(
                "Current tab",
                "Read a page shared with the Qyroq Tab extension.",
                if shared {
                    entry("Disconnect", Action::Disconnect).into()
                } else {
                    entry("Connect", Action::Pair).into()
                }
            )
        ];
        panel = panel
            .push(
                text(if external {
                    format!("Session · {}", self.browser_session.label())
                } else {
                    "Session".into()
                })
                .size(17),
            )
            .push(container(modes).style(theme::panel))
            .push(text("Saved sites").size(17))
            .push(
                container(item(
                    "Site list",
                    "Import web addresses from a history JSON file.",
                    entry("Import…", Action::Pick).into(),
                ))
                .style(theme::panel),
            );
        if !self.local_data.sites.is_empty() || !self.local_data.extensions.is_empty() {
            panel = panel.push(text(self.local_data.summary()).size(14).color(t.secondary));
        }
        panel = panel.push(
            button(
                text(if self.browser_advanced {
                    "−  Advanced"
                } else {
                    "+  Advanced"
                })
                .size(15),
            )
            .style(theme::quiet)
            .on_press(Message::Browser(Action::Advanced)),
        );
        if self.browser_advanced {
            for id in &self.local_data.extensions {
                panel = panel.push(text(format!("Disabled · {id}")).size(12));
            }
            panel = panel.push(entry("Delete local profile", Action::Clear));
            panel=panel.push(column![
            matches!(self.browser_session,BrowserSession::Shared(_)).then(||entry("Verify tab",Action::CheckTab)),
            text("Connect to your running browser on this computer. Tasks and links use new tabs with your existing sign-in. No profile copy. Only enable local debugging on a trusted device.").size(12),
            text("Chrome · Enable remote debugging at chrome://inspect/#remote-debugging and approve the connection in Chrome.").size(12),
            row![entry("Connect Chrome",Action::Use(BrowserSession::Chrome)),entry("Connect Chromium",Action::Use(BrowserSession::Chromium)),entry("Connect Edge",Action::Use(BrowserSession::Edge))].spacing(8),
            text("Firefox · Start Firefox with --remote-debugging-port 9223 or enter your chosen port.").size(12),
            row![text_input("Firefox port",&self.browser_port).width(90).style(theme::input).on_input(|port|Message::Browser(Action::FirefoxPort(port))),
            button("Connect Firefox").style(theme::primary).on_press_maybe(available.then_some(Message::Browser(Action::UseFirefox)))].spacing(10),
            ].spacing(8));
        }
        panel.into()
    }

    pub(super) fn update_browser(&mut self, action: Action) -> Task<Message> {
        let id = self.session;
        let available = self.tasks.is_empty() && !self.browser_connecting && !self.page_loading;
        match action {
            Action::Move(x, y) => self.web.cursor = Some((x, y)),
            Action::Leave => {
                self.web.cursor = None;
                self.web.pressed = None;
            }
            Action::Press if available => self.web.pressed = self.web.cursor,
            Action::Gesture(wheel)
                if !self.web.agent
                    && self.tasks.is_empty()
                    && !self.browser_connecting
                    && self.browser_session == BrowserSession::Temporary =>
            {
                let Some(end) = self.web.cursor else {
                    return Task::none();
                };
                if self.page_loading {
                    if let Some((dx, dy)) = wheel {
                        let (x, y) = self.web.pending.unwrap_or_default();
                        self.web.pending = Some((x + dx, y + dy));
                    }
                    return Task::none();
                }
                let start = if wheel.is_some() {
                    end
                } else if let Some(p) = self.web.pressed.take() {
                    p
                } else {
                    return Task::none();
                };
                let engine = self.web.engine.clone();
                self.page_loading = true;
                self.page_request += 1;
                let request = self.page_request;
                return Task::perform(
                    async move {
                        let action = async {
                            let mut guard = engine.lock().await;
                            let browser = guard.as_mut().ok_or("Reopen the page to interact.")?;
                            let url = browser.preview_input(start, end, wheel).await?;
                            let image = browser.preview_jpeg().await.ok_or(
                                "Page preview unavailable. Check the page before continuing.",
                            )?;
                            let mut page = Preview::new(url.clone(), Some(image));
                            page.links = browser.page_links().await;
                            Ok::<_, qyroq_core::Error>((url, page))
                        };
                        tokio::time::timeout(Duration::from_secs(8), action)
                            .await
                            .map_err(|_| "Page timed out. Check before retrying.".to_string())?
                            .map_err(|e| e.to_string())
                    },
                    move |result| Message::Browser(Action::Updated(id, request, result)),
                );
            }
            Action::Updated(owner, request, result)
                if owner == id && request == self.page_request =>
            {
                self.page_loading = false;
                let pending = self.web.pending.take();
                match result {
                    Ok((url, page)) if !self.web.agent => {
                        if self.web.history.get(self.web.index) != Some(&url) {
                            self.web.visit(url);
                        }
                        self.browser_preview = Some((id, page));
                        if pending.is_some() {
                            return self.update_browser(Action::Gesture(pending));
                        }
                    }
                    Err(error) if !self.web.agent => {
                        self.browser_preview = Some((id, Preview::new(error, None)))
                    }
                    _ => {}
                }
            }
            Action::Pair if available => {
                self.browser_connecting = true;
                self.browser_status = "Click Qyroq Tab in your browser within 60 seconds.".into();
                return Task::perform(
                    async {
                        qyroq_core::shared_tab::pair()
                            .await
                            .map_err(|e| e.to_string())
                    },
                    move |r| Message::Browser(Action::Paired(id, r)),
                );
            }
            Action::Paired(owner, result) => {
                if owner == id {
                    self.browser_connecting = false;
                }
                match result {
                    Ok((key, label)) if owner == id && self.tasks.is_empty() => {
                        self.save_browser(BrowserSession::Shared(key));
                        if self.browser_session == BrowserSession::Shared(key) {
                            self.browser_status =
                                format!("Paired {label}. Type “baca tab aktif” in chat.");
                        } else {
                            qyroq_core::shared_tab::revoke(key)
                        }
                    }
                    Ok((key, _)) => qyroq_core::shared_tab::revoke(key),
                    Err(e) if owner == id => self.browser_status = e,
                    _ => (),
                }
            }
            Action::Disconnect => self.save_browser(BrowserSession::Temporary),
            Action::CheckTab if available => {
                if let BrowserSession::Shared(key) = self.browser_session {
                    return Task::perform(
                        async move {
                            qyroq_core::shared_tab::request(key, "check")
                                .await
                                .map_err(|e| e.to_string())
                        },
                        move |r| Message::Browser(Action::CheckedTab(id, key, r)),
                    );
                }
            }
            Action::CheckedTab(owner, key, result)
                if owner == id && self.browser_session == BrowserSession::Shared(key) =>
            {
                self.browser_status = result
                    .map(|origin| format!("Verified {origin}"))
                    .unwrap_or_else(|e| e)
            }
            Action::Local | Action::SignIn if available => {
                let key = match browser_profile::local_id(&self.store, id) {
                    Ok(k) => k,
                    Err(e) => {
                        self.browser_status = e.to_string();
                        return Task::none();
                    }
                };
                self.save_browser(BrowserSession::Persistent(key));
                if matches!(action, Action::SignIn)
                    && self.browser_session == BrowserSession::Persistent(key)
                {
                    self.browser_connecting = true;
                    self.browser_status =
                        "Finish sign-in in Chromium, then close its window.".into();
                    return Task::perform(
                        async move {
                            Browser::sign_in_locally(key)
                                .await
                                .map_err(|e| e.to_string())
                        },
                        move |result| Message::Browser(Action::SignInEnded(id, result)),
                    );
                }
            }
            Action::SignInEnded(owner, result) if owner == id => {
                self.browser_connecting = false;
                self.browser_status = result
                    .map(|_| "Profile closed. Sign-in depends on the site.".into())
                    .unwrap_or_else(|e| e);
            }
            Action::Pick if available => {
                self.confirm_clear = false;
                self.pending_data = None;
                self.browser_connecting = true;
                return Task::perform(
                    async {
                        let Some(file) = rfd::AsyncFileDialog::new()
                            .add_filter("JSON", &["json"])
                            .pick_file()
                            .await
                        else {
                            return Ok(None);
                        };
                        tokio::task::spawn_blocking(move || {
                            Data::read(file.path()).map(Some).map_err(|e| e.to_string())
                        })
                        .await
                        .map_err(|_| "Import interrupted.".to_owned())?
                    },
                    move |r| Message::Browser(Action::Picked(id, r)),
                );
            }
            Action::Picked(owner, result) if owner == id => {
                self.browser_connecting = false;
                match result {
                    Ok(data) => {
                        self.browser_status.clear();
                        self.pending_data = data.map(|data| Selection {
                            data,
                            ..Default::default()
                        })
                    }
                    Err(e) => self.browser_status = e,
                }
            }
            Action::Advanced => self.browser_advanced = !self.browser_advanced,
            Action::Search(q) => {
                if let Some(s) = &mut self.pending_data {
                    s.query = q.trim_start().to_ascii_lowercase();
                }
            }
            Action::Select(site, on) => {
                if let Some(s) = &mut self.pending_data {
                    s.select(site, on);
                }
            }
            Action::SelectVisible(on) => {
                if let Some(s) = &mut self.pending_data {
                    s.select_visible(on);
                }
            }
            Action::Apply if available => {
                if let Some(selection) = &self.pending_data {
                    let data = selection.selected();
                    if data.sites.is_empty() && data.extensions.is_empty() {
                        return Task::none();
                    }
                    match data.save(&self.store, id) {
                        Ok(()) => {
                            self.pending_data = None;
                            self.local_data = data;
                            self.browser_status = "Imported locally.".into()
                        }
                        Err(e) => self.browser_status = e.to_string(),
                    }
                }
            }
            Action::Cancel => {
                self.pending_data = None;
                self.confirm_clear = false;
            }
            Action::Clear if available => {
                self.pending_data = None;
                if !self.confirm_clear {
                    self.confirm_clear = true;
                    return Task::none();
                }
                self.confirm_clear = false;
                match browser_profile::clear_local(&self.store, id) {
                    Ok(()) => {
                        self.local_data = Data::default();
                        self.save_browser(BrowserSession::Temporary);
                    }
                    Err(e) => self.browser_status = e.to_string(),
                }
            }
            Action::Open => self.switch_tab(super::ToolTab::Browser),
            Action::Details => self.web.details = !self.web.details,
            Action::Notice(reason) => self.web.notice = Some(reason),
            Action::AddressMenu => self.web.address_menu = !self.web.address_menu,
            Action::CopyAddress => {
                self.web.address_menu = false;
                if self.web.address.is_empty() {
                    self.web.notice = Some("Alamat masih kosong.");
                } else {
                    return iced::clipboard::write(self.web.address.clone());
                }
            }
            Action::PasteAddress => {
                self.web.address_menu = false;
                return Task::perform(super::update::read_clipboard(), move |value| {
                    Message::Browser(Action::Pasted(id, value))
                });
            }
            Action::Pasted(session, value) => {
                if session == id && self.web.active {
                    if let Some(value) = value.filter(|v| v.len() <= 4096 && !v.trim().is_empty()) {
                        return self.update_browser(Action::Address(value.trim().to_owned()));
                    }
                    self.web.notice = Some("Clipboard kosong atau alamat terlalu panjang.");
                }
            }
            Action::Address(value) => {
                self.web.notice = None;
                self.web.address_menu = false;
                if value.len() <= 4096 {
                    self.web.address = value;
                }
            }
            Action::Go => {
                let input = self.web.address.trim();
                if !available {
                    return self.update_browser(Action::Notice("Tunggu proses aktif selesai."));
                }
                if input.is_empty() {
                    self.web.notice = Some("Masukkan alamat situs.");
                    return Task::none();
                }
                let url = if input.contains("://") {
                    input.to_owned()
                } else {
                    format!("https://{input}")
                };
                return self.update_browser(Action::Read(url));
            }
            Action::Bookmark => {
                let Some(url) = self
                    .web
                    .history
                    .get(self.web.index)
                    .filter(|_| !self.web.agent)
                else {
                    return self
                        .update_browser(Action::Notice("Buka halaman sebelum menyimpan markah."));
                };
                let mut bookmarks = self.web.bookmarks.clone();
                let removed = bookmarks.contains(url);
                if removed {
                    bookmarks.retain(|v| v != url);
                } else if bookmarks.len() < 32 {
                    bookmarks.push(url.clone());
                } else {
                    return self.update_browser(Action::Notice("Daftar markah penuh."));
                }
                if let Ok(value) = serde_json::to_string(&bookmarks)
                    && self
                        .store
                        .set_setting(&format!("browser:bookmarks:{id}"), &value)
                        .is_ok()
                {
                    self.web.bookmarks = bookmarks;
                    self.web.notice = Some(if removed {
                        "Markah dihapus."
                    } else {
                        "Markah tersimpan."
                    });
                } else {
                    self.web.notice = Some("Markah gagal disimpan.");
                }
            }
            Action::History(i) => {
                if let Some(url) = self.web.history.get(i).cloned()
                    && !self.page_loading
                    && self.tasks.is_empty()
                {
                    self.web.index = i;
                    return self.update_browser(Action::Read(url));
                }
            }
            Action::Close => {
                self.page_loading = false;
                self.tabs.retain(|t| *t != super::ToolTab::Browser);
                self.web = Tab::default();
                self.browser_preview = None;
                self.page_request += 1;
            }
            Action::Page(id, request, page) => {
                self.page_loading = false;
                if request == self.page_request && id == self.session {
                    self.browser_preview = Some((id, page));
                }
            }
            Action::Read(url) => {
                if self.page_loading || self.browser_connecting || !self.tasks.is_empty() {
                    return Task::none();
                }
                self.switch_tab(super::ToolTab::Browser);
                if url.len() > 4096 || Browser::web_url(&url).is_err() {
                    self.web.address.clear();

                    self.web.active = true;
                    self.browser_preview = Some((
                        self.session,
                        Preview::new("Use an HTTP(S) address without credentials.".into(), None),
                    ));
                    return Task::none();
                }
                self.web.visit(url.clone());
                let engine = self.web.engine.clone();
                let viewport = (
                    (super::layout::columns(self.width, self.left, self.right, false).center - 38.)
                        as u32,
                    (self.height - 254.) as u32,
                );
                self.page_loading = true;
                let id = self.session;
                self.page_request += 1;
                let request = self.page_request;
                let session = self.browser_session;
                self.browser_preview = Some((id, Preview::new("Loading…".into(), None)));
                return Task::perform(
                    async move {
                        match tokio::time::timeout(
                            Duration::from_secs(35),
                            read_page(session, url, engine, viewport),
                        )
                        .await
                        {
                            Ok(result) => {
                                result.unwrap_or_else(|e| Preview::new(e.to_string(), None))
                            }
                            Err(_) => Preview::new("Page load timed out.".into(), None),
                        }
                    },
                    move |page| Message::Browser(Action::Page(id, request, page)),
                );
            }
            Action::FirefoxPort(port) => self.browser_port = port,
            Action::Checked(owner, session, result) if owner == id && self.browser_connecting => {
                self.browser_connecting = false;
                match result {
                    Err(error) => self.browser_status = error,
                    Ok(()) if self.tasks.is_empty() => self.save_browser(session),
                    Ok(()) => {
                        self.browser_status = "Task running. Import again after it finishes.".into()
                    }
                }
            }
            Action::UseFirefox => {
                if let Ok(port @ 1024..) = self.browser_port.trim().parse::<u16>() {
                    return self.update_browser(Action::Use(BrowserSession::Firefox(port)));
                }
                self.browser_status = "Enter a Firefox port from 1024 to 65535.".into();
            }
            Action::Use(session)
                if self.tasks.is_empty() && !self.browser_connecting && !self.page_loading =>
            {
                if session == BrowserSession::Temporary {
                    self.save_browser(session);
                } else {
                    self.browser_connecting = true;
                    self.browser_status = "Connecting to your browser…".into();
                    return Task::perform(
                        async move {
                            tokio::time::timeout(
                                Duration::from_secs(30),
                                Browser::check_import(session),
                            )
                            .await
                            .map_err(|_| "Connection timed out.".to_owned())?
                            .map_err(|e| e.to_string())
                        },
                        move |result| Message::Browser(Action::Checked(id, session, result)),
                    );
                }
            }
            _ => (),
        }
        Task::none()
    }

    fn save_browser(&mut self, session: BrowserSession) {
        let value = match session {
            BrowserSession::Persistent(_) => "persistent".into(),
            BrowserSession::Chromium => "chromium".into(),
            BrowserSession::Edge => "edge".into(),
            BrowserSession::Temporary | BrowserSession::Shared(_) => "temporary".into(),
            BrowserSession::Chrome => "chrome".into(),
            BrowserSession::Firefox(port) => port.to_string(),
        };
        match self
            .store
            .set_setting(&format!("browser:selection:{}", self.session), &value)
        {
            Err(error) => self.browser_status = error.to_string(),
            Ok(()) => {
                self.tabs.retain(|t| *t != super::ToolTab::Browser);
                self.web = Tab::default();
                if let BrowserSession::Shared(old) = self.browser_session {
                    qyroq_core::shared_tab::revoke(old);
                }
                self.browser_session = session;
                self.browser_status = format!("Selected {}", session.label());
                self.browser_preview = None;
                self.page_request += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filtered_selection_preserves_hidden_sites() {
        let mut s = Selection::default();
        s.data
            .sites
            .extend(["https://one.test".into(), "https://two.test".into()]);
        s.query = "one".into();
        s.select_visible(false);
        assert_eq!(
            s.selected().sites.into_iter().collect::<Vec<_>>(),
            ["https://two.test"]
        );
        s.select_visible(true);
        s.select("https://unknown.test".into(), false);
        assert!(s.excluded.is_empty());
    }
    #[test]
    fn reject_unsafe_addresses() {
        assert!(Browser::web_url("file:///tmp/page").is_err());
        assert!(Browser::web_url("https://example:secret@example.org").is_err());
        assert!(Browser::web_url("https://example.org").is_ok());
    }
    #[test]
    fn history_branches_and_is_bounded() {
        let mut tab = Tab::default();
        for i in 0..80 {
            tab.visit(format!("https://example.org/{i}"))
        }
        assert_eq!(tab.history.len(), 64);
        tab.index = 1;
        tab.visit("https://example.org/new".into());
        assert_eq!(tab.history.len(), 3);
        assert_eq!(tab.index, 2);
    }
}
