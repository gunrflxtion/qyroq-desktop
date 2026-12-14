use super::{App, Message};
use crate::theme;
use iced::{
    Element, Font,
    widget::{button, column, text, text_editor},
};

#[derive(Debug, Clone)]
pub enum Action {
    Edit(text_editor::Action),
    Save,
}

impl App {
    pub(super) fn plugin_settings(&self) -> Element<'_, Message> {
        column![
            text("Local MCP plugins").size(16),
            text(r#"Each entry has a unique name, argv, and enabled. Set enabled to true to allow the agent to use a plugin."#).size(12),
            text_editor(&self.plugin_editor)
                .font(Font::MONOSPACE)
                .height(210)
                .style(theme::editor)
                .on_action(|action| Message::Plugin(Action::Edit(action))),
            button("Save plugins").style(theme::primary).on_press(Message::Plugin(Action::Save)),
            text(&self.plugin_status).size(12),
        ].spacing(12).into()
    }

    pub(super) fn update_plugins(&mut self, action: Action) {
        match action {
            Action::Edit(edit) => self.plugin_editor.perform(edit),
            Action::Save => {
                let input = self.plugin_editor.text();
                self.plugin_status = qyroq_core::plugins::parse(&input)
                    .and_then(|plugins| {
                        self.store
                            .set_setting("plugins:local", &serde_json::to_string(&plugins)?)?;
                        Ok(format!(
                            "{} enabled.",
                            plugins.iter().filter(|plugin| plugin.enabled).count()
                        ))
                    })
                    .unwrap_or_else(|error| error.to_string());
            }
        }
    }
}
