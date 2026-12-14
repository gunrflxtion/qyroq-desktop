use super::{App, Message, Route};
use crate::theme;
use iced::{
    Element,
    widget::{button, column, row, text, text_input},
};
use qyroq_core::integrations::BrowserSession;
use std::process::{Command, Stdio};

#[derive(Debug, Clone)]
pub enum Action {
    Use(BrowserSession),
    FirefoxPort(String),
    UseFirefox,
    OpenChromeSetup,
}

impl App {
    pub(super) fn browser_settings(&self) -> Element<'_, Message> {
        let available = !self.busy;
        column![
            text(format!("Active browser: {}", self.browser_session.label())).size(14),
            button("Use temporary browser")
                .style(theme::outlined)
                .on_press_maybe(available.then_some(Message::Browser(Action::Use(BrowserSession::Temporary)))),
            text("Signed-in Chrome").size(16),
            text("Attach to Chrome with remote debugging enabled, or use a dedicated Chrome profile. Sign in manually once in that profile.").size(12),
            row![
                button("Open Chrome setup").style(theme::outlined)
                    .on_press(Message::Browser(Action::OpenChromeSetup)),
                button("Use Chrome").style(theme::primary)
                    .on_press_maybe(available.then_some(Message::Browser(Action::Use(BrowserSession::Chrome)))),
            ].spacing(10),
            text("Signed-in Firefox").size(16),
            text("Attach to Firefox on this port or open a dedicated Firefox profile. Sign in manually once in that profile.").size(12),
            row![
                text_input("Firefox port", &self.browser_port).width(90).style(theme::input)
                    .on_input(|port| Message::Browser(Action::FirefoxPort(port))),
                button("Use Firefox").style(theme::primary)
                    .on_press_maybe(available.then_some(Message::Browser(Action::UseFirefox))),
            ].spacing(10),
            text(&self.browser_status).size(12),
        ].spacing(12).into()
    }

    pub(super) fn update_browser(&mut self, action: Action) {
        let result = match action {
            Action::FirefoxPort(port) => {
                self.browser_port = port;
                return;
            }
            Action::Use(session) if !self.busy => self
                .store
                .set_setting(
                    "browser:session",
                    if session == BrowserSession::Temporary {
                        "temporary"
                    } else {
                        "chrome"
                    },
                )
                .map_err(|e| e.to_string())
                .map(|_| {
                    self.browser_session = session;
                    self.route = Route::Chat;
                }),
            Action::UseFirefox if !self.busy => self.firefox_port().and_then(|port| {
                self.store
                    .set_setting("browser:session", &port.to_string())
                    .map_err(|e| e.to_string())?;
                self.browser_session = BrowserSession::Firefox(port);
                self.route = Route::Chat;
                Ok(())
            }),
            Action::OpenChromeSetup => start_browser(
                &["/usr/bin/google-chrome", "/usr/bin/google-chrome-stable"],
                &["chrome://inspect/#remote-debugging"],
            ),
            _ => return,
        };
        if let Err(error) = result {
            self.browser_status = error;
        }
    }

    fn firefox_port(&self) -> Result<u16, String> {
        self.browser_port
            .trim()
            .parse()
            .ok()
            .filter(|port| *port >= 1024)
            .ok_or_else(|| "Enter a Firefox port from 1024 to 65535.".into())
    }
}

fn start_browser(executables: &[&str], arguments: &[&str]) -> Result<(), String> {
    let executable = executables
        .iter()
        .find(|path| std::path::Path::new(path).is_file())
        .ok_or("The browser executable was not found.")?;
    let mut child = Command::new(executable)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not start the browser: {error}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
