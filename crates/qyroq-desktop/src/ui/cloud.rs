use super::{App, Message, ThemeMode};
use crate::theme;
use iced::{
    Element, Task,
    widget::{button, column, row, text, text_input},
};

#[derive(Debug, Clone)]
pub enum Action {
    Repo(String),
    Token(String),
    Connect,
    Connected(Result<(), String>),
    Sync(bool),
    Finished(Result<String, String>),
}

impl App {
    pub(super) fn cloud_settings(&self) -> Element<'_, Message> {
        let available = !self.syncing
            && self.tasks.is_empty()
            && !self.automation.pending()
            && !self.restoring_checkpoint;
        let enabled = available && !self.sync_repo.trim().is_empty();
        column![
            text("Private GitHub repository").size(13),
            text_input("owner/repository", &self.sync_repo)
                .style(theme::input)
                .on_input_maybe(available.then_some(|repo| Message::Cloud(Action::Repo(repo)))),
            text("Shares GitHub credentials with Semi-Hybrid. Sync includes desktop preferences, chat text, and provider profiles. API keys stay on this computer.").size(12),
            row![
                button(if self.syncing { "Syncing…" } else { "Sync now" })
                    .style(theme::primary)
                    .on_press_maybe(enabled.then_some(Message::Cloud(Action::Sync(false)))),
                button("Pull & merge")
                    .style(theme::outlined)
                    .on_press_maybe(enabled.then_some(Message::Cloud(Action::Sync(true)))),
            ].spacing(10),
            row![
                text_input("GitHub token", &self.sync_token)
                    .secure(true).style(theme::input)
                    .on_input_maybe(available.then_some(|value| Message::Cloud(Action::Token(value)))),
                button("Connect GitHub").style(theme::outlined)
                    .on_press_maybe((available && !self.sync_token.trim().is_empty())
                        .then_some(Message::Cloud(Action::Connect))),
            ].spacing(10),
            text(&self.sync_status).size(12),
        ].spacing(12).into()
    }

    pub(super) fn update_cloud(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::Repo(repo) if !self.syncing => self.sync_repo = repo,
            Action::Token(token) if !self.syncing => self.sync_token = token,
            Action::Connect if !self.syncing && !self.sync_token.trim().is_empty() => {
                let token = std::mem::take(&mut self.sync_token).trim().to_owned();
                self.sync_status = "Saving GitHub token…".into();
                self.syncing = true;
                return Task::perform(
                    async move {
                        qyroq_core::hybrid::store_github_token(&token)
                            .await
                            .map_err(|error| error.to_string())
                    },
                    |result| Message::Cloud(Action::Connected(result)),
                );
            }
            Action::Connected(result) => {
                self.syncing = false;
                self.sync_status = result
                    .map(|()| "GitHub token saved for Cloud Sync and Semi-Hybrid.".into())
                    .unwrap_or_else(|error| error);
                if self.closing {
                    return self.close();
                }
            }

            Action::Sync(pull)
                if !self.syncing
                    && self.tasks.is_empty()
                    && !self.automation.pending()
                    && !self.restoring_checkpoint =>
            {
                let repo = match qyroq_core::cloud_sync::repository(&self.sync_repo)
                    .and_then(|repo| self.store.set_setting("sync:repo", &repo).map(|()| repo))
                {
                    Ok(repo) => repo,
                    Err(error) => {
                        self.sync_status = error.to_string();
                        return Task::none();
                    }
                };
                self.sync_repo = repo.clone();
                self.sync_status = "Connecting to GitHub…".into();
                self.syncing = true;
                let database = self.database.clone();
                return Task::perform(
                    async move {
                        qyroq_core::cloud_sync::sync(&database, &repo, pull)
                            .await
                            .map_err(|error| error.to_string())
                    },
                    |result| Message::Cloud(Action::Finished(result)),
                );
            }
            Action::Finished(result) => {
                self.syncing = false;
                self.sync_status = match result {
                    Ok(status) => self
                        .reload_synced_data()
                        .map(|()| status)
                        .unwrap_or_else(|error| error.to_string()),
                    Err(error) => error,
                };
                if self.closing {
                    return self.close();
                }
            }
            _ => {}
        }
        Task::none()
    }

    fn reload_synced_data(&mut self) -> qyroq_core::Result<()> {
        self.agents = self.store.sessions()?;
        self.theme_mode = serde_json::from_str(&self.store.setting("theme", "\"System\"")?)
            .unwrap_or(ThemeMode::System);
        self.left = self.store.setting("ui:left", "open")? == "open";
        self.right = self.store.setting("ui:right", "open")? == "open";
        self.window_transparency = self
            .store
            .setting("ui:window_transparency", "")?
            .parse()
            .ok()
            .filter(|value| *value <= 100);
        self.level = serde_json::from_str(&self.store.setting("native:level", "\"High\"")?)
            .unwrap_or(super::Level::High);
        self.load_profiles()?;
        self.refresh_choices()?;
        self.reload()
    }
}
