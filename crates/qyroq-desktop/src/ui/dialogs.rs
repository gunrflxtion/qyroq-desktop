use super::*;
use crate::{
    icons::{self, Icon},
    theme,
};
use iced::{
    Element, Font, Length, alignment,
    widget::{
        self, Space, button, column, container, mouse_area, pick_list, row, scrollable, text,
        text_input,
    },
};

impl App {
    pub(super) fn dialog(&self) -> Option<Element<'_, Message>> {
        let body: Element<'_, Message> = if let Some((request, _)) = &self.permission {
            column![
                text("Allow this action?").size(19),
                scrollable(text(request).font(Font::MONOSPACE).size(12)).height(Length::Fill),
                row![
                    Space::new().width(Length::Fill),
                    button("Deny")
                        .padding([8, 18])
                        .style(theme::outlined)
                        .on_press(Message::Permission(false)),
                    button("Allow Once")
                        .padding([8, 18])
                        .style(theme::primary)
                        .on_press(Message::Permission(true))
                ]
                .spacing(10)
            ]
            .spacing(16)
            .into()
        } else if self.provider_dialog {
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
                            .on_press_maybe((!self.saving).then_some(Message::RemoveEndpoint(0)),)
                    )
                    .padding([3, 8])
                    .align_right(Length::Fill)
                ]
                .width(Length::Fill),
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
                        provider,
                        text("API Key"),
                        key,
                        endpoints,
                        text("Model"),
                        models,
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
            WorkspacePanel::Review { text, .. } => self.document("Review", text),
            WorkspacePanel::File { title, text } => self.document(title, text),
            WorkspacePanel::Terminal => {
                let editor = container(
                    mouse_area(
                        widget::text_editor(&self.terminal_editor)
                            .on_action(Message::TerminalEdit)
                            .key_binding(|key| {
                                if key.key
                                    == iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter)
                                    && (key.modifiers.is_empty() || key.modifiers.command())
                                {
                                    Some(text_editor::Binding::Custom(Message::RunCommand))
                                } else {
                                    text_editor::Binding::from_key_press(key)
                                }
                            })
                            .height(Length::Fill)
                            .size(12)
                            .font(Font::MONOSPACE)
                            .padding(10)
                            .style(theme::editor),
                    )
                    .on_right_press(Message::TextMenu(TextTarget::Terminal, true)),
                )
                .width(Length::Fill)
                .height(Length::Fill);
                let mut col = column![
                    self.dialog_header("Terminal"),
                    text(self.workspace.to_string_lossy().into_owned())
                        .size(11)
                        .color(self.tokens().muted),
                    editor,
                ]
                .spacing(14);
                if self.terminal_menu {
                    col = col.push(self.text_menu(TextTarget::Terminal));
                }
                col.into()
            }
        };
        Some(
            container(body)
                .padding(22)
                .height(Length::Fill)
                .width(Length::Fill)
                .into(),
        )
    }

    fn document<'a>(&self, title: &'a str, content: &'a str) -> Element<'a, Message> {
        column![
            self.dialog_header(title),
            scrollable(text(content).font(Font::MONOSPACE).size(12)).height(Length::Fill),
        ]
        .spacing(14)
        .into()
    }

    fn dialog_header<'a>(&self, title: &'a str) -> Element<'a, Message> {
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
