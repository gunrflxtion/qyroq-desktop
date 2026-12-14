use super::*;
use crate::{
    icons::{self, Icon},
    theme,
};
use iced::{
    Element, Font, Length, alignment,
    widget::{
        self, Space, button, column, container, pick_list, row, scrollable, text, text_input,
    },
};

impl App {
    pub(super) fn dialog(&self) -> Option<Element<'_, Message>> {
        let body: Element<'_, Message> = if self.provider_dialog {
            let t = self.tokens();
            let provider = pick_list(Service::ALL, Some(self.service), Message::Service)
                .style(theme::pick_list_style)
                .width(Length::Fill)
                .padding(10)
                .text_size(13);
            let key = widget::stack![
                text_input("Enter API key", &self.key)
                    .secure(!self.peek)
                    .on_input(Message::Key)
                    .padding(iced::Padding {
                        top: 10.,
                        right: 42.,
                        bottom: 10.,
                        left: 10.
                    })
                    .width(Length::Fill)
                    .style(theme::input),
                container(
                    button(icons::view(Icon::Eye))
                        .padding(7)
                        .style(theme::quiet)
                        .on_press(Message::Peek)
                )
                .padding([3, 8])
                .align_right(Length::Fill)
            ]
            .width(Length::Fill);
            let endpoints = column![
                text("Endpoints").size(13),
                self.field_context(
                    ProviderField::Endpoint,
                    true,
                    widget::stack![
                        text_input("https://api.example.com/v1", &self.endpoint)
                            .on_input(|value| Message::EndpointAt(0, value))
                            .padding(iced::Padding {
                                top: 10.,
                                right: 36.,
                                bottom: 10.,
                                left: 10.
                            })
                            .width(Length::Fill)
                            .style(theme::input),
                        container(
                            button(icons::view(Icon::Close))
                                .padding(7)
                                .style(theme::quiet)
                                .on_press_maybe(
                                    (!self.saving).then_some(Message::RemoveEndpoint(0)),
                                )
                        )
                        .padding([3, 8])
                        .align_right(Length::Fill)
                    ]
                    .width(Length::Fill)
                ),
                text("First endpoint is used for chat")
                    .size(11)
                    .color(t.muted),
            ]
            .spacing(8);
            let models = widget::combo_box(
                &self.models,
                "Select or enter a model",
                if self.model.is_empty() {
                    None
                } else {
                    Some(&self.model)
                },
                Message::Model,
            )
            .on_input(Message::Model)
            .input_style(theme::input)
            .padding(10)
            .size(13)
            .width(Length::Fill);
            let actions = row![
                button(if self.testing {
                    "Testing…"
                } else {
                    "Test Connection"
                })
                .padding([9, 14])
                .style(theme::outlined)
                .on_press_maybe((!self.testing && !self.saving).then_some(Message::Test)),
                Space::new().width(Length::Fill),
                button("Cancel")
                    .padding([9, 18])
                    .style(theme::outlined)
                    .on_press(Message::Dismiss),
                button(if self.saving { "Saving…" } else { "Save" })
                    .padding([9, 20])
                    .style(theme::primary)
                    .on_press_maybe((!self.saving).then_some(Message::Save))
            ]
            .spacing(10)
            .align_y(alignment::Vertical::Center);
            column![
                self.dialog_header("Edit Provider"),
                scrollable(
                    column![
                        text("Provider"),
                        self.field_context(ProviderField::Service, true, provider),
                        text("API Key"),
                        self.field_context(ProviderField::Key, true, key),
                        endpoints,
                        text("Model"),
                        self.field_context(ProviderField::Model, true, models),
                    ]
                    .spacing(12)
                )
                .height(Length::Fill),
                actions,
            ]
            .spacing(14)
            .into()
        } else {
            return None;
        };
        let t = self.tokens();
        let (width, height) = if self.provider_dialog {
            (520., 480.)
        } else {
            (760., 520.)
        };
        Some(
            container(body)
                .padding(22)
                .width(width)
                .height(height)
                .style(move |theme| {
                    let mut color = t.inset;
                    color.a = 1.0;
                    container::Style {
                        background: Some(color.into()),
                        ..theme::panel(theme)
                    }
                })
                .into(),
        )
    }
    pub(super) fn workspace_tool(&self) -> Option<Element<'_, Message>> {
        let body = match &self.workspace_panel {
            WorkspacePanel::Chat => return None,
            WorkspacePanel::Review {
                text: diff, view, ..
            } => column![
                self.dialog_header("Review"),
                button("Checkpoints & Recovery")
                    .style(theme::outlined)
                    .on_press(Message::Checkpoints),
                row(tools::GitView::ALL.into_iter().map(|(item, label)| {
                    button(label)
                        .style(if item == *view {
                            theme::selected
                        } else {
                            theme::outlined
                        })
                        .on_press(Message::GitReview(item))
                        .into()
                }))
                .spacing(8),
                scrollable(text(diff).font(Font::MONOSPACE).size(12)).height(Length::Fill)
            ]
            .spacing(14)
            .into(),
            WorkspacePanel::Checkpoints => self.checkpoint_panel(),
            WorkspacePanel::File { title, text } => self.document(title, text),
            WorkspacePanel::Terminal => self.terminal_panel(),
        };
        Some(
            container(body)
                .padding(22)
                .height(Length::Fill)
                .width(Length::Fill)
                .into(),
        )
    }

    fn checkpoint_panel(&self) -> Element<'_, Message> {
        let mut entries = column![].spacing(8);
        let available = !self.busy && !self.restoring_checkpoint;
        for checkpoint in &self.checkpoints {
            let id = checkpoint.action_id;
            let detail = match (checkpoint.created_file, checkpoint.interrupted) {
                (true, false) => "Created by the agent",
                (false, false) => "Previous content",
                (true, true) => "New file from interrupted run",
                (false, true) => "Previous content from interrupted run",
            };
            entries = entries.push(
                row![
                    column![text(&checkpoint.path).size(14), text(detail).size(11)]
                        .spacing(4)
                        .width(Length::Fill),
                    button("Restore…")
                        .style(theme::outlined)
                        .on_press_maybe(available.then_some(Message::SelectCheckpoint(Some(id))))
                ]
                .spacing(12)
                .align_y(alignment::Vertical::Center),
            );
            if self.selected_checkpoint == Some(id) {
                let label = if checkpoint.created_file {
                    "Remove file"
                } else {
                    "Restore file"
                };
                entries = entries.push(
                    row![
                        text(if checkpoint.created_file {
                            "Remove this file created by the agent?"
                        } else {
                            "Replace this file with its previous contents?"
                        })
                        .width(Length::Fill),
                        button("Cancel").style(theme::outlined).on_press_maybe(
                            (!self.restoring_checkpoint).then_some(Message::SelectCheckpoint(None))
                        ),
                        button(label)
                            .style(theme::primary)
                            .on_press_maybe(available.then_some(Message::RestoreCheckpoint(id))),
                    ]
                    .spacing(8)
                    .align_y(alignment::Vertical::Center),
                );
            }
        }
        if self.checkpoints.is_empty() && self.checkpoint_status.is_empty() {
            entries = entries.push(text(
                "No recoverable file changes for this chat and workspace.",
            ));
        }
        column![
            self.dialog_header("Checkpoints & Recovery"),
            button("Back to Review")
                .style(theme::outlined)
                .on_press(Message::Diff),
            text("Restore changes made with the agent’s workspace file tools.").size(12),
            scrollable(entries).height(Length::Fill),
            text(&self.checkpoint_status).size(12),
        ]
        .spacing(14)
        .into()
    }

    fn document<'a>(&self, title: &'a str, content: &'a str) -> Element<'a, Message> {
        column![
            self.dialog_header(title),
            scrollable(text(content).font(Font::MONOSPACE).size(12)).height(Length::Fill),
        ]
        .spacing(14)
        .into()
    }

    pub(super) fn dialog_header<'a>(&self, title: &'a str) -> Element<'a, Message> {
        row![
            text(title).size(19).width(Length::Fill),
            button(icons::view(Icon::Close))
                .style(theme::quiet)
                .on_press(Message::Dismiss)
        ]
        .spacing(12)
        .align_y(alignment::Vertical::Center)
        .into()
    }
}
