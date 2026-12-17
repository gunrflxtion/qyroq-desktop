use super::*;
use crate::{
    icons::{self, Icon},
    theme,
};
use iced::{
    Border, Color, Element, Font, Length, alignment,
    widget::{
        self, Space, button, column, container, mouse_area, pick_list, row, rule, scrollable, text,
        text_input,
    },
};

fn context_style(theme: &Theme) -> container::Style {
    let mut style = theme::panel(theme);
    let mut color = ThemeTokens::for_theme(theme).card;
    color.a = 1.;
    style.background = Some(color.into());
    style.shadow = iced::Shadow {
        color: Color::from_rgba(0., 0., 0., 0.28),
        offset: iced::Vector::new(0., 3.),
        blur_radius: 8.,
    };
    style
}

fn icon_button<'a>(icon: Icon, message: Message) -> iced::widget::Button<'a, Message> {
    button(icons::view(icon))
        .padding(7)
        .style(theme::quiet)
        .on_press(message)
}
/// Keep the dropdown label centered with its chevron on the right.
fn centered_dropdown<'a>(label: String, size: f32) -> Element<'a, Message> {
    widget::stack![
        container(
            text(label)
                .size(size)
                .wrapping(widget::text::Wrapping::None)
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .align_y(alignment::Vertical::Center),
        container(icons::view(Icon::Chevron).width(12).height(12))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(alignment::Horizontal::Right)
            .align_y(alignment::Vertical::Center),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}
/// Copy and selection actions for a chat bubble.
fn bubble_menu_items<'a>(index: usize) -> Element<'a, Message> {
    column![
        button(text("Copy").size(12))
            .width(Length::Fill)
            .padding([7, 10])
            .style(theme::quiet)
            .on_press(Message::CopyBubbleSelection(index)),
        button(text("Select All").size(12))
            .width(Length::Fill)
            .padding([7, 10])
            .style(theme::quiet)
            .on_press(Message::BubbleEdit(index, text_editor::Action::SelectAll)),
    ]
    .spacing(2)
    .padding(4)
    .into()
}
fn nav<'a>(
    icon: Icon,
    label: &'a str,
    active: bool,
    message: Message,
    compact: bool,
) -> Element<'a, Message> {
    let body: Element<'_, Message> = if compact {
        icons::view(icon).into()
    } else {
        row![icons::view(icon), text(label).size(12)]
            .spacing(9)
            .align_y(alignment::Vertical::Center)
            .into()
    };
    button(body)
        .width(Length::Fill)
        .padding([9, 10])
        .style(if active {
            theme::selected
        } else if label == "New Agent" {
            theme::outlined
        } else {
            theme::quiet
        })
        .on_press(message)
        .into()
}
impl App {
    /// Window corner radius: square when the window fills the whole screen
    /// (maximized / fullscreen), rounded otherwise. A rounded corner on a
    /// maximized window would show the desktop behind it, since the window
    /// is transparent.
    fn corner_radius(&self) -> f32 {
        if self.maximized { 0. } else { 12. }
    }

    pub(super) fn view(&self) -> Element<'_, Message> {
        let cols = layout::columns(self.width, self.left, self.right, self.route != Route::Chat);
        let mut panes = row![self.rail(cols.left), self.center(cols.center)]
            .width(Length::Fill)
            .height(Length::Fill);
        if cols.right > 0. {
            panes = panes.push(self.inspector());
        }
        let t = self.tokens();
        let body = column![self.titlebar(), panes]
            .width(Length::Fill)
            .spacing(0);
        let radius = self.corner_radius();
        let window = container(body)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.base.into()),
                text_color: Some(t.text),
                border: Border {
                    radius: radius.into(),
                    width: 1.,
                    color: t.border,
                },
                ..Default::default()
            });
        let window = crate::frame::wrap(window);
        if let Some(dialog) = self.dialog() {
            widget::stack![
                window,
                widget::opaque(
                    container(dialog)
                        .center_x(Length::Fill)
                        .center_y(Length::Fill)
                        .style(|_| container::Style {
                            background: Some(Color::from_rgba(0., 0., 0., 0.45).into()),
                            ..Default::default()
                        })
                )
            ]
            .into()
        } else {
            window
        }
    }
    fn titlebar(&self) -> Element<'_, Message> {
        let dot = |color: Color, message| {
            button(
                container(Space::new().width(10).height(10)).style(move |_| container::Style {
                    background: Some(color.into()),
                    border: Border {
                        radius: 10.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            )
            .padding(3)
            .style(theme::quiet)
            .on_press(message)
        };
        #[cfg(not(target_os = "macos"))]
        let controls = row![
            dot(Color::from_rgb8(255, 95, 86), Message::Close),
            dot(Color::from_rgb8(255, 189, 46), Message::Minimize),
            dot(Color::from_rgb8(39, 201, 63), Message::Maximize)
        ]
        .spacing(3)
        .width(92)
        .padding([0, 10]);
        #[cfg(target_os = "macos")]
        let controls = Space::new().width(92);
        let title = mouse_area(
            container(text("QYROQ").size(13))
                .center_x(Length::Fill)
                .center_y(36),
        )
        .on_press(Message::Drag);
        let t = self.tokens();
        let radius = self.corner_radius();
        container(
            row![controls, title, Space::new().width(92)]
                .width(Length::Fill)
                .align_y(alignment::Vertical::Center),
        )
        .height(36)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.title.into()),
            border: Border {
                radius: iced::border::Radius {
                    top_left: radius,
                    top_right: radius,
                    ..Default::default()
                },
                width: 1.,
                color: t.border,
            },
            ..Default::default()
        })
        .into()
    }
    fn rail(&self, width: f32) -> Element<'_, Message> {
        let settings = self.route != Route::Chat;
        let compact = !settings && width <= 52.;
        let mut top = column![].spacing(8);
        if settings {
            top = top
                .push(nav(
                    Icon::Back,
                    "Settings",
                    false,
                    Message::Route(Route::Chat),
                    false,
                ))
                .push(Space::new().height(12));
            for (route, icon, label) in [
                (Route::General, Icon::General, "General"),
                (Route::Appearance, Icon::Appearance, "Appearance"),
                (Route::Providers, Icon::Provider, "Providers"),
                (Route::Mcp, Icon::Mcp, "MCP"),
                (Route::Lsp, Icon::Lsp, "LSP"),
                (Route::Automation, Icon::Automation, "Automation"),
                (Route::Plugins, Icon::Plugins, "Plugins"),
                (Route::CloudSync, Icon::CloudSync, "Cloud Sync"),
                (Route::Browser, Icon::Browser, "Browser"),
                (Route::Advanced, Icon::Advanced, "Advanced"),
            ] {
                top = top.push(nav(
                    icon,
                    label,
                    self.route == route,
                    Message::Route(route),
                    false,
                ));
            }
        } else {
            top = top.push(
                container(icon_button(Icon::PanelLeft, Message::Left)).align_right(Length::Fill),
            );
            top = top.push(nav(
                Icon::Plus,
                "New Agent",
                false,
                Message::NewAgent,
                compact,
            ));
            if !compact {
                top = top.push(
                    row![icons::view(Icon::Agents), text("Agents").size(11)]
                        .spacing(6)
                        .align_y(alignment::Vertical::Center),
                );
                let mut list = column![].spacing(4);
                for agent in &self.agents {
                    if self.renaming == Some(agent.id) {
                        list = list.push(
                            row![
                                text_input("Agent name", &self.rename_text)
                                    .on_input(Message::RenameText)
                                    .on_submit(Message::RenameCommit)
                                    .padding([9, 10])
                                    .size(13)
                                    .width(Length::Fill)
                                    .style(theme::input),
                                button(text("×").size(14))
                                    .padding([9, 6])
                                    .style(theme::quiet)
                                    .on_press(Message::RenameCancel),
                            ]
                            .spacing(4)
                            .align_y(alignment::Vertical::Center),
                        );
                    } else {
                        let active = agent.id == self.session;
                        let label = match self.tasks.get(&agent.id) {
                            Some(task) if task.permission.is_some() => {
                                format!("{} · Review", agent.title)
                            }
                            Some(_) => format!("{} · Running", agent.title),
                            None => agent.title.clone(),
                        };
                        let mut inner = row![
                            button(text(label).size(13))
                                .width(Length::Fill)
                                .padding([9, 10])
                                .style(if active {
                                    theme::selected
                                } else {
                                    theme::quiet
                                })
                                .on_press(Message::SelectAgent(agent.id)),
                        ]
                        .spacing(4)
                        .align_y(alignment::Vertical::Center);
                        // Show delete only when the pointer is over the row.
                        if self.hovered_agent == Some(agent.id) {
                            inner = inner.push(
                                button(text("×").size(14))
                                    .padding([9, 6])
                                    .style(theme::quiet)
                                    .on_press(Message::DeleteAgent(agent.id)),
                            );
                        }
                        let row = container(
                            mouse_area(inner)
                                .on_enter(Message::AgentHover(Some(agent.id)))
                                .on_exit(Message::AgentHover(None))
                                .on_right_press(Message::AgentMenu(Some(agent.id))),
                        )
                        .width(Length::Fill);
                        list = list.push(row);
                        if self.agent_menu == Some(agent.id) {
                            list = list.push(
                                container(
                                    column![
                                        button(text("Rename").size(12))
                                            .width(Length::Fill)
                                            .padding([7, 10])
                                            .style(theme::quiet)
                                            .on_press(Message::RenameAgent(agent.id)),
                                        button(text("Delete").size(12))
                                            .width(Length::Fill)
                                            .padding([7, 10])
                                            .style(theme::quiet)
                                            .on_press(Message::DeleteAgent(agent.id)),
                                    ]
                                    .spacing(2),
                                )
                                .padding(4)
                                .style(theme::panel),
                            );
                        }
                    }
                }
                top = top.push(scrollable(list).height(Length::Fill).width(Length::Fill));
            }
        }
        let t = self.tokens();
        let radius = self.corner_radius();
        let status_color = if !self.tasks.is_empty() {
            Color::from_rgb8(210, 153, 34)
        } else if self.connected == Some(true) {
            Color::from_rgb8(63, 185, 80)
        } else {
            t.muted
        };
        let footer: Element<'_, Message> = if compact {
            container(text("●").size(10).color(status_color))
                .center_x(Length::Fill)
                .into()
        } else {
            row![
                text("●").size(9).color(status_color),
                text(match self.tasks.len() {
                    0 => "Agent idle".into(),
                    1 => "1 active task".into(),
                    count => format!("{count} active tasks"),
                })
                .size(10),
                text(match self.connected {
                    Some(true) => "· Connected",
                    Some(false) => "· Not connected",
                    None => "",
                })
                .size(10)
                .color(t.muted)
            ]
            .spacing(4)
            .into()
        };
        let bottom = column![
            rule::horizontal(1),
            container(nav(
                Icon::Settings,
                "Settings",
                settings,
                Message::Route(Route::General),
                compact
            ))
            .padding(if compact { 8 } else { 14 }),
            rule::horizontal(1),
            container(footer).padding(if compact { 8 } else { 12 }),
        ];
        container(column![
            container(top).padding(if compact { 8 } else { 14 }),
            Space::new().height(Length::Fill),
            bottom
        ])
        .width(width)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.sidebar.into()),
            border: Border {
                color: t.border,
                width: 1.,
                radius: iced::border::Radius {
                    bottom_left: radius,
                    ..Default::default()
                },
            },
            ..Default::default()
        })
        .into()
    }
    fn center(&self, width: f32) -> Element<'_, Message> {
        let content = if self.route == Route::Chat {
            self.chat()
        } else {
            self.settings()
        };
        // The inspector sits at the window's bottom-right corner when shown
        // (right panel open on the Chat route); otherwise the center does.
        let inspector_shown = self.right && self.route == Route::Chat;
        let radius = self.corner_radius();
        let t = self.tokens();
        container(content)
            .width(width)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.canvas.into()),
                border: Border {
                    radius: iced::border::Radius {
                        bottom_right: if inspector_shown { 0. } else { radius },
                        ..Default::default()
                    },
                    ..Default::default()
                },
                ..Default::default()
            })
            .into()
    }
    fn task_tabs(&self) -> Element<'_, Message> {
        let mut tabs = row![].spacing(6);
        for tab in std::iter::once(ToolTab::Chat).chain(self.tabs.iter().copied()) {
            let (icon, label) = match tab {
                ToolTab::Chat => (Icon::Chat, "Chat"),
                ToolTab::Browser => (Icon::Browser, "Browser"),
                ToolTab::Review => (Icon::Review, "Review"),
                ToolTab::Terminal => (Icon::Terminal, "Terminal"),
                ToolTab::File => (Icon::Folder, "Open File"),
                ToolTab::Settings => (Icon::Settings, "Agent Setting"),
            };
            let active = tab == self.current_tab();
            let entry = row![
                button(
                    row![icons::view(icon).width(15).height(15), text(label).size(12)]
                        .spacing(6)
                        .align_y(alignment::Vertical::Center)
                )
                .padding([5, 9])
                .style(theme::quiet)
                .on_press(Message::SwitchTab(tab)),
                (tab != ToolTab::Chat).then(|| button(
                    icons::view(Icon::Close).width(12).height(12)
                )
                .padding(5)
                .style(theme::quiet)
                .on_press(Message::CloseTab(tab)))
            ]
            .align_y(alignment::Vertical::Center);
            tabs = tabs.push(container(entry).style(move |theme| {
                let mut style = theme::panel(theme);
                if !active {
                    style.border.width = 0.;
                    style.background = Some(
                        theme::ThemeTokens::for_theme(theme)
                            .border
                            .scale_alpha(0.23)
                            .into(),
                    );
                }
                style.border.radius = iced::border::Radius {
                    top_left: 7.,
                    top_right: 7.,
                    ..Default::default()
                };
                style
            }));
        }
        scrollable(tabs)
            .direction(widget::scrollable::Direction::Horizontal(
                widget::scrollable::Scrollbar::new()
                    .width(3)
                    .scroller_width(3),
            ))
            .width(Length::Fill)
            .into()
    }
    fn chat(&self) -> Element<'_, Message> {
        let t = self.tokens();
        if self.session == 0 {
            let notice = if self.status.ends_with(" dihapus.") {
                self.status.as_str()
            } else {
                ""
            };
            return container(text(notice).color(t.secondary))
                .center(Length::Fill)
                .into();
        }
        let top = row![
            self.task_tabs(),
            (self.current_tab() == ToolTab::Chat && self.chat_scroll > 1.).then(
                || widget::tooltip(
                    icon_button(Icon::ArrowDown, Message::ScrollToLatest),
                    "Jump to latest message",
                    widget::tooltip::Position::Bottom,
                )
            ),
            if !self.right {
                icon_button(Icon::PanelRight, Message::Right)
            } else {
                button(Space::new().width(17).height(17)).style(theme::quiet)
            }
        ];
        let top = container(column![top, rule::horizontal(1)]).padding(iced::Padding {
            top: 10.,
            bottom: 12.,
            left: 18.,
            right: 18.,
        });
        let mut feed = column![]
            .spacing(18)
            .width(Length::Fill)
            .max_width(760)
            .padding([18, 4]);
        for (index, bubble) in self.bubbles.iter().enumerate() {
            if bubble.role == "user" {
                let body = widget::text_editor(&bubble.editor)
                    .on_action(move |action| Message::BubbleEdit(index, action))
                    .height(Length::Shrink)
                    .size(13)
                    .padding(0)
                    .style(theme::editor);
                let copy = button(icons::view(Icon::Copy).width(14).height(14))
                    .padding([2, 6])
                    .style(theme::quiet)
                    .on_press(Message::CopyBubble(index));
                let bubble_body = column![
                    container(
                        container(bubble.files.iter().fold(
                            column![body].spacing(6),
                            |col, file| {
                                col.push(
                                    container(text(file).size(12))
                                        .padding([5, 8])
                                        .style(theme::panel),
                                )
                            }
                        ))
                        .padding([12, 16])
                        .max_width(
                            ((self.width
                                - if self.left { 220. } else { 52. }
                                - if self.right { 260. } else { 0. })
                            .min(760.)
                                * 0.65)
                                .max(220.),
                        )
                        .style(theme::panel),
                    )
                    .align_right(Length::Fill),
                    row![Space::new().width(Length::Fill), copy],
                ]
                .spacing(4);
                feed = feed.push(self.bubble_context(index, bubble_body));
            } else {
                let mut card = column![].spacing(12);
                if !bubble.reasoning.is_empty() {
                    card = card.push(
                        button(
                            text(if bubble.expanded {
                                "⌄ Reasoning"
                            } else {
                                "› Reasoning"
                            })
                            .size(12),
                        )
                        .style(theme::quiet)
                        .on_press(Message::Reasoning(index)),
                    );
                    if bubble.expanded {
                        card = card.push(
                            container(text(&bubble.reasoning).size(12).color(t.secondary))
                                .padding(12)
                                .style(move |_| container::Style {
                                    background: Some(t.inset.into()),
                                    ..Default::default()
                                }),
                        );
                    }
                }
                if let Some(content) = &bubble.formatted
                    && !bubble.selecting
                {
                    card = card.push(
                        markdown::view(
                            content.items(),
                            markdown::Settings::with_text_size(14, self.theme()),
                        )
                        .map(Message::Link),
                    );
                } else {
                    card = card.push(
                        widget::text_editor(&bubble.editor)
                            .on_action(move |action| Message::BubbleEdit(index, action))
                            .height(Length::Shrink)
                            .size(13)
                            .padding(0)
                            .style(theme::editor),
                    );
                }
                let copy = button(icons::view(Icon::Copy).width(14).height(14))
                    .padding([2, 6])
                    .style(theme::quiet)
                    .on_press(Message::CopyBubble(index));
                let bubble_body = column![
                    container(card)
                        .padding([16, 20])
                        .width(Length::Fill)
                        .style(theme::panel),
                    row![
                        Space::new().width(Length::Fill),
                        bubble.formatted.as_ref().map(|_| button(
                            text(if bubble.selecting {
                                "Preview"
                            } else {
                                "Select text"
                            })
                            .size(12)
                        )
                        .style(theme::quiet)
                        .on_press(Message::ToggleSelection(index))),
                        copy
                    ],
                ]
                .spacing(4);
                feed = feed.push(self.bubble_context(index, bubble_body));
            }
        }
        let task = self.tasks.get(&self.session);
        if let Some(request) = task.and_then(|task| task.permission.as_ref()) {
            use qyroq_core::agent::Approval;
            feed = feed.push(
                container(
                    column![
                        text(&request.title).size(15),
                        request.scope.as_ref().map(|scope| text(scope).size(12)),
                        container(
                            scrollable(text(&request.details).font(Font::MONOSPACE).size(12))
                                .height(Length::Shrink)
                        )
                        .max_height(160.),
                        row![
                            Space::new().width(Length::Fill),
                            button("Deny")
                                .width(100)
                                .padding([8, 18])
                                .style(theme::outlined)
                                .on_press(Message::Permission(request.id, Approval::Deny)),
                            button("Allow")
                                .width(112)
                                .padding([8, 18])
                                .style(theme::primary)
                                .on_press(Message::Permission(request.id, Approval::Allow)),
                            request.rememberable.then(|| button("Allow for This Task")
                                .padding([8, 18])
                                .style(theme::outlined)
                                .on_press(Message::Permission(request.id, Approval::Always))),
                        ]
                        .spacing(10),
                    ]
                    .spacing(12),
                )
                .padding([16, 20])
                .width(Length::Fill)
                .style(theme::panel),
            );
        } else if let Some(task) = task {
            let body: Element<'_, Message> = if task.live_markdown.items().is_empty() {
                text(&task.progress).color(t.muted).into()
            } else {
                markdown::view(
                    task.live_markdown.items(),
                    markdown::Settings::with_text_size(14, self.theme()),
                )
                .map(Message::Link)
            };
            feed = feed.push(
                container(body)
                    .padding([16, 20])
                    .width(Length::Fill)
                    .style(theme::panel),
            );
        }
        if !self.busy()
            && !self.saving
            && !self.testing
            && !matches!(
                self.status.as_str(),
                "Ready" | "Completed" | "Settings saved" | "Provider selected"
            )
            && !self.status.starts_with("Connected")
            && !self.bubbles.last().is_some_and(|b| {
                b.role == "assistant"
                    && (b.raw.starts_with("Tugas berhenti.")
                        || b.raw.starts_with("Tindakan ditolak."))
                    && !self.status.is_empty()
                    && (b.raw.contains(self.status.as_str())
                        || (b.raw.starts_with("Tindakan ditolak.")
                            && self.status.contains("Action denied")))
            })
        {
            let mut notice =
                column![
                    text(&self.status)
                        .size(12)
                        .color(if self.status.ends_with(" dihapus.") {
                            t.secondary
                        } else {
                            Color::from_rgb8(248, 81, 73)
                        })
                ]
                .spacing(8);
            if self.can_resume {
                notice = notice.push(
                    button("Resume task")
                        .style(theme::outlined)
                        .on_press(Message::Resume),
                );
            }
            feed = feed.push(container(notice).padding(12).style(theme::panel));
        }
        let session = self.session;
        let feed = scrollable(container(feed).center_x(Length::Fill))
            .anchor_bottom()
            .on_scroll(move |viewport| Message::ChatScrolled(session, viewport.absolute_offset().y))
            .id("chat-feed")
            .height(Length::Fill);
        let composer = self.composer();
        column![
            top,
            if self.web.active {
                self.browser_panel()
            } else {
                self.workspace_tool().unwrap_or_else(|| Element::from(feed))
            },
            container(composer).padding([13, 18]).center_x(Length::Fill)
        ]
        .height(Length::Fill)
        .into()
    }
    fn composer(&self) -> Element<'_, Message> {
        let input = widget::text_editor(&self.editor)
            .placeholder("Ask anything...")
            .on_action(Message::Editor)
            .key_binding(|key| {
                if key.key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter)
                    && (key.modifiers.is_empty() || key.modifiers.command())
                {
                    Some(text_editor::Binding::Custom(Message::Send))
                } else {
                    text_editor::Binding::from_key_press(key)
                }
            })
            .height(44)
            .size(14)
            .padding(2)
            .style(theme::editor);
        let input = self.text_context(TextTarget::Composer, container(input).width(Length::Fill));
        let center = layout::columns(self.width, self.left, self.right, false).center;
        let project = self
            .workspace
            .file_name()
            .and_then(|p| p.to_str())
            .unwrap_or("Default Project");
        let name = project
            .chars()
            .take(if center < 600. { 7 } else { 18 })
            .collect::<String>();
        let available = (center - 44.).min(760.) - 24.;
        let compact = available < 416.;
        let access_width = if available < 504. { 76. } else { 90. };
        let choice_width = if available < 504. {
            ((available - 262.) / 2.).clamp(76., 110.)
        } else {
            110.
        };
        let left_controls = row![
            icon_button(Icon::Attach, Message::Attach)
                .padding(3)
                .width(24)
                .height(24),
            crate::popover::access(
                button(centered_dropdown(
                    self.access_mode.to_string(),
                    if self.access_mode == AccessMode::Ask {
                        9.
                    } else {
                        10.
                    },
                ))
                .padding([3, 6])
                .width(access_width)
                .height(24)
                .style(theme::outlined)
                .on_press(Message::AccessMenu(!self.access_popup)),
                self.access_popup.then(|| self.access_menu())
            ),
            crate::popover::access(
                button(centered_dropdown(
                    match self.hybrid {
                        HybridState::Preparing => "Hybrid …",
                        HybridState::Failed(_) => "Hybrid !",
                        HybridState::Off => "Hybrid",
                        _ => "Hybrid ✓",
                    }
                    .to_owned(),
                    10.,
                ))
                .padding([3, 6])
                .width(access_width)
                .height(24)
                .style(theme::outlined)
                .on_press(Message::HybridMenu(!self.hybrid_popup)),
                self.hybrid_popup.then(|| self.hybrid_menu())
            ),
            button(centered_dropdown(name, 10.))
                .padding([3, 6])
                .width(choice_width)
                .height(24)
                .style(theme::outlined)
                .on_press(Message::PickProject),
        ]
        .spacing(6);
        let right_controls = row![
            crate::popover::model(
                button(centered_dropdown(
                    if self.model.is_empty() {
                        "Select model".to_string()
                    } else {
                        self.model.clone()
                    },
                    10.,
                ))
                .padding([3, 6])
                .width(choice_width)
                .height(24)
                .style(theme::outlined)
                .on_press(Message::ModelMenu(!self.model_popup)),
                self.model_popup.then(|| self.model_menu())
            ),
            button(if self.busy() { "Stop" } else { "Send" })
                .width(44)
                .height(24)
                .padding([3, 6])
                .style(theme::send)
                .on_press(if self.busy() {
                    Message::Stop
                } else {
                    Message::Send
                })
        ]
        .spacing(6)
        .align_y(alignment::Vertical::Center);
        let toolbar: Element<'_, Message> = if compact {
            column![
                left_controls,
                container(right_controls).align_right(Length::Fill)
            ]
            .spacing(6)
            .into()
        } else {
            row![
                left_controls,
                Space::new().width(Length::Fill),
                right_controls
            ]
            .spacing(6)
            .into()
        };
        let mut body = column![input].spacing(8);
        if !self.attachments.is_empty() {
            let mut files = row![].spacing(5);
            for (index, path) in self.attachments.iter().enumerate() {
                files = files.push(
                    button(
                        text(format!(
                            "{} ×",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ))
                        .size(10),
                    )
                    .style(theme::quiet)
                    .on_press(Message::RemoveAttachment(index)),
                );
            }
            body = body.push(files);
        }
        container(body.push(toolbar))
            .padding(12)
            .max_width(if self.current_tab() == ToolTab::Chat {
                760.
            } else {
                f32::INFINITY
            })
            .width(Length::Fill)
            .style(theme::panel)
            .into()
    }
    fn model_menu(&self) -> Element<'_, Message> {
        let t = self.tokens();
        let mut items = column![].spacing(2);
        if self.model_choices.is_empty() {
            items = items.push(
                text("Configure a provider in Settings")
                    .size(11)
                    .color(t.muted),
            );
        }
        for choice in &self.model_choices {
            let selected = Some(choice.profile) == self.profile_id && choice.model == self.model;
            let mut label = column![text(&choice.model).size(12)].spacing(3);
            if self
                .model_choices
                .iter()
                .any(|other| other.profile != choice.profile && other.model == choice.model)
                && let Some(profile) = self.profiles.iter().find(|p| p.id == choice.profile)
            {
                label = label.push(
                    text(format!("Profile #{} · {}", profile.id, profile.endpoint))
                        .size(10)
                        .color(t.muted),
                );
            }
            items = items.push(
                button(
                    row![
                        label,
                        Space::new().width(Length::Fill),
                        text(if selected { "✓" } else { "" })
                            .size(12)
                            .color(t.accent)
                    ]
                    .spacing(8),
                )
                .padding([7, 8])
                .width(Length::Fill)
                .style(if selected {
                    theme::outlined
                } else {
                    theme::quiet
                })
                .on_press_maybe((!self.busy()).then(|| Message::ChooseModel(choice.clone()))),
            );
        }
        let supported = qyroq_core::provider::effort_supported(&self.config());
        let mut levels = row![].spacing(3);
        for level in [Level::Low, Level::High, Level::Max] {
            levels = levels.push(
                button(text(level.to_string()).size(11))
                    .width(Length::Fill)
                    .padding([5, 8])
                    .style(if self.level == level {
                        theme::primary
                    } else {
                        theme::quiet
                    })
                    .on_press_maybe((supported && !self.busy()).then_some(Message::Level(level))),
            );
        }
        container(
            column![
                container(scrollable(items).height(Length::Shrink)).max_height(220),
                rule::horizontal(1),
                text("Reasoning Effort").size(10).color(t.muted),
                levels
            ]
            .spacing(8),
        )
        .padding(8)
        .width(248)
        .style(move |_| {
            let mut s = theme::panel(&self.theme());
            let mut color = t.card;
            color.a = 0.96;
            s.background = Some(color.into());
            s.shadow = iced::Shadow {
                color: Color::from_rgba(0., 0., 0., 0.3),
                offset: iced::Vector::new(0., 3.),
                blur_radius: 14.,
            };
            s
        })
        .into()
    }
    fn access_menu(&self) -> Element<'_, Message> {
        let mut choices = column![].spacing(2);
        for mode in [AccessMode::Full, AccessMode::Ask, AccessMode::ReadOnly] {
            choices = choices.push(
                button(row![
                    text(mode.to_string()).size(11),
                    Space::new().width(Length::Fill),
                    text(if mode == self.access_mode { "✓" } else { "" }).size(11)
                ])
                .padding([7, 8])
                .width(Length::Fill)
                .style(if mode == self.access_mode {
                    theme::outlined
                } else {
                    theme::quiet
                })
                .on_press_maybe((!self.busy()).then_some(Message::Access(mode))),
            );
        }
        container(choices)
            .padding(6)
            .width(160)
            .style(|theme| {
                let mut s = theme::panel(theme);
                let mut color = self.tokens().card;
                color.a = 0.96;
                s.background = Some(color.into());
                s
            })
            .into()
    }
    fn hybrid_menu(&self) -> Element<'_, Message> {
        let t = self.tokens();
        let mut col = column![
            widget::toggler(matches!(
                self.hybrid,
                HybridState::On { .. } | HybridState::OnCodespaces { .. } | HybridState::Preparing
            ))
            .label("Hybrid")
            .size(14)
            .text_size(11)
            .on_toggle(Message::HybridSwitch),
        ]
        .spacing(8);
        match &self.hybrid {
            HybridState::On {
                account, project, ..
            } => {
                col = col.push(text(format!("Hybrid enabled · {account}")).size(12));
                col = col.push(text(format!("Project: {project}")).size(11).color(t.muted));
                col = col.push(
                    text(
                        "Medium and high terminal commands run remotely. Files and Git stay local.",
                    )
                    .size(11)
                    .color(t.muted),
                );
            }
            HybridState::OnCodespaces {
                account,
                repo,
                codespace,
            } => {
                col = col.push(text(format!("Hybrid enabled · {account}")).size(12));
                col = col.push(
                    text(if codespace.is_empty() {
                        format!("{repo} · On demand")
                    } else {
                        format!("{repo} / {codespace}")
                    })
                    .size(11)
                    .color(t.muted),
                );
                col = col.push(
                    text("Terminal commands for medium and high tasks run remotely. SSH is checked on first use. Files and Git stay local.")
                        .size(11)
                        .color(t.muted),
                );
            }
            HybridState::Preparing => {
                col = col.push(text("Setting up Cloud Hybrid…").size(12));
                col = col.push(
                    text(if self.hybrid_cloud == "codespaces" {
                        "Checking GitHub and repository access…"
                    } else {
                        "Sign in to Google in your browser."
                    })
                    .size(11)
                    .color(t.muted),
                );
            }
            HybridState::Failed(error) => {
                col = col.push(
                    text(format!("Failed: {error}"))
                        .size(12)
                        .color(Color::from_rgb8(248, 81, 73)),
                );
                col = col.push(self.cloud_picker());
                col = col.push(self.hybrid_connect_form());
            }
            HybridState::Off => {
                col = col.push(text("Cloud Hybrid disabled").size(12));
                col = col.push(
                    text("Medium and high workload tasks run locally.")
                        .size(11)
                        .color(t.muted),
                );
                col = col.push(self.cloud_picker());
                col = col.push(self.hybrid_connect_form());
            }
        }
        container(col)
            .padding(10)
            .width(300)
            .style(|theme| {
                let mut s = theme::panel(theme);
                let mut color = self.tokens().card;
                color.a = 0.96;
                s.background = Some(color.into());
                s.shadow = iced::Shadow {
                    color: Color::from_rgba(0., 0., 0., 0.3),
                    offset: iced::Vector::new(0., 3.),
                    blur_radius: 14.,
                };
                s
            })
            .into()
    }
    /// Cloud Shell and Codespaces backend picker.
    fn cloud_picker(&self) -> Element<'_, Message> {
        let t = self.tokens();
        column![
            text("Cloud").size(11).color(t.muted),
            row![
                button(text("Cloud Shell").size(11))
                    .padding([4, 8])
                    .style(if self.hybrid_cloud == "shell" {
                        theme::primary
                    } else {
                        theme::outlined
                    })
                    .on_press(Message::HybridCloud("shell".into())),
                button(text("Codespaces").size(11))
                    .padding([4, 8])
                    .style(if self.hybrid_cloud == "codespaces" {
                        theme::primary
                    } else {
                        theme::outlined
                    })
                    .on_press(Message::HybridCloud("codespaces".into())),
            ]
            .spacing(6),
        ]
        .spacing(4)
        .into()
    }
    fn hybrid_connect_form(&self) -> Element<'_, Message> {
        let t = self.tokens();
        if self.hybrid_cloud == "codespaces" {
            return column![
                text("Codespaces setup").size(11).color(t.muted),
                text_input("GitHub repository (owner/name)", &self.hybrid_repo)
                    .on_input(Message::HybridRepo)
                    .padding(8)
                    .style(theme::input),
                text_input(
                    "GitHub token (optional if gh is authenticated)",
                    &self.hybrid_github_token,
                )
                .secure(true)
                .on_input(Message::HybridGithubToken)
                .padding(8)
                .style(theme::input),
                button("Connect Codespaces")
                    .padding([7, 12])
                    .style(theme::primary)
                    .on_press_maybe(
                        (!self.hybrid_repo.trim().is_empty())
                            .then_some(Message::HybridConnect),
                    ),
                text("A classic GitHub token needs the repo and codespace scopes. Qyroq stores it in Secret Service.")
                    .size(10)
                    .color(t.muted),
            ]
            .spacing(8)
            .into();
        }
        column![
            text("Google setup").size(11).color(t.muted),
            text_input("OAuth client ID", &self.hybrid_client_id)
                .on_input(Message::HybridClientId)
                .padding(8)
                .style(theme::input),
            text_input("OAuth client secret", &self.hybrid_client_secret)
                .secure(true)
                .on_input(Message::HybridClientSecret)
                .padding(8)
                .style(theme::input),
            button("Connect Google")
                .padding([7, 12])
                .style(theme::primary)
                .on_press_maybe(
                    (!self.hybrid_client_id.trim().is_empty()
                        && !self.hybrid_client_secret.trim().is_empty())
                    .then_some(Message::HybridConnect),
                ),
            text("Create a desktop OAuth client in Google Cloud Console. Qyroq stores the client secret in Secret Service.")
                .size(10)
                .color(t.muted),
        ]
        .spacing(8)
        .into()
    }
    fn bubble_context<'a>(
        &self,
        index: usize,
        base: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        crate::popover::context(
            base,
            (self.bubble_menu == Some(index)).then(|| {
                container(bubble_menu_items(index))
                    .width(160)
                    .style(context_style)
                    .into()
            }),
            Message::BubbleMenu(Some(index)),
            Message::BubbleMenu(None),
            self.context_point,
        )
    }

    pub(super) fn text_context<'a>(
        &'a self,
        target: TextTarget,
        base: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let open = match target {
            TextTarget::Composer => self.editor_menu,
            TextTarget::Terminal => self.terminal_menu,
        };
        crate::popover::context(
            base,
            open.then(|| self.text_menu(target)),
            Message::TextMenu(target, true),
            Message::TextMenu(target, false),
            self.context_point,
        )
    }

    pub(super) fn field_context<'a>(
        &'a self,
        field: ProviderField,
        in_dialog: bool,
        base: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        if self.provider_dialog != in_dialog {
            return base.into();
        }
        let menu = (self.field_menu == Some(field)).then(|| {
            let item = |label: String, action: Option<Message>| {
                button(text(label).size(12))
                    .width(Length::Fill)
                    .padding([5, 9])
                    .style(theme::quiet)
                    .on_press_maybe(action)
            };
            let mut items = column![].spacing(2);
            if field == ProviderField::Service {
                for service in Service::ALL {
                    items = items.push(item(
                        service.to_string(),
                        (!self.saving).then_some(Message::Service(service)),
                    ));
                }
            } else {
                if field != ProviderField::Key {
                    items = items.push(item("Copy field".into(), Some(Message::FieldCopy(field))));
                }
                items = items.push(item(
                    "Replace with clipboard".into(),
                    (!self.saving).then_some(Message::FieldPaste(field)),
                ));
            }
            container(items)
                .padding(4)
                .width(185)
                .style(context_style)
                .into()
        });
        crate::popover::context(
            base,
            menu,
            Message::FieldMenu(Some(field)),
            Message::FieldMenu(None),
            self.context_point,
        )
    }

    /// Context menu for the composer and terminal.
    pub(super) fn text_menu(&self, target: TextTarget) -> Element<'_, Message> {
        let item = |label: &'static str, msg: Message| {
            button(text(label).size(11))
                .style(theme::quiet)
                .width(Length::Fill)
                .padding([4, 8])
                .on_press(msg)
        };
        let mut menu = column![].spacing(2);
        if target == TextTarget::Composer {
            menu = menu.push(item("Cut", Message::TextCut(target)));
        }
        container(
            menu.push(item("Copy", Message::TextCopy(target)))
                .push(item("Paste", Message::TextPaste(target)))
                .push(item("Select All", Message::TextSelectAll(target))),
        )
        .width(160)
        .padding(4)
        .style(context_style)
        .into()
    }
    fn inspector(&self) -> Element<'_, Message> {
        let t = self.tokens();
        let radius = self.corner_radius();
        let mut cards = column![].spacing(10);
        for (icon, title, subtitle, message) in [
            (
                Icon::Review,
                "Review",
                "Review changes & diff",
                Message::Diff,
            ),
            (
                Icon::Terminal,
                "Terminal",
                "Open integrated shell",
                Message::Terminal,
            ),
            (
                Icon::Folder,
                "Open File",
                "Browse & open workspace files",
                Message::OpenFile,
            ),
            // Per-agent settings. One card only: it opens the Agent Setting
            // panel, which lists this agent's own Skills, Memory, Soul,
            // Identity, User, and Agents files.
            (
                Icon::Settings,
                "Agent Setting",
                "Configure agent settings & options",
                Message::AgentSettings,
            ),
            (
                Icon::Browser,
                "Browser",
                "Browse web pages & preview",
                Message::Browser(browser::Action::Open),
            ),
        ] {
            cards = cards.push(
                button(
                    row![
                        container(icons::view(icon).width(20).height(20))
                            .padding(8)
                            .style(theme::panel),
                        column![text(title).size(13), text(subtitle).size(10).color(t.muted)]
                            .spacing(5)
                    ]
                    .spacing(10)
                    .align_y(alignment::Vertical::Center),
                )
                .width(Length::Fill)
                .padding(12)
                .style(theme::outlined)
                .on_press_maybe((self.session != 0).then_some(message)),
            );
        }
        container(
            column![
                row![
                    Space::new().width(Length::Fill),
                    icon_button(Icon::PanelRight, Message::Right)
                ],
                Space::new().height(28),
                cards,
                Space::new().height(Length::Fill),
                text(if self.busy() {
                    "● Agent busy · Executing task"
                } else {
                    "● Agent idle · Awaiting user input"
                })
                .size(10)
                .color(t.muted)
            ]
            .spacing(14),
        )
        .padding(12)
        .width(260)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.sidebar.into()),
            border: Border {
                color: t.border,
                width: 1.,
                radius: iced::border::Radius {
                    bottom_right: radius,
                    ..Default::default()
                },
            },
            ..Default::default()
        })
        .into()
    }
    fn settings(&self) -> Element<'_, Message> {
        let t = self.tokens();
        let title = match self.route {
            Route::General => "General Settings",
            Route::Appearance => "Appearance",
            Route::Mcp => "MCP",
            Route::Lsp => "LSP",
            Route::Automation => "Automation",
            Route::Plugins => "Plugins",
            Route::CloudSync => "Cloud Sync",
            Route::Browser => "Browser",
            Route::Advanced => "Advanced Settings",
            _ => "Providers",
        };
        let mut content = column![text(title).size(24), rule::horizontal(1)]
            .spacing(25)
            .max_width(680)
            .width(Length::Fill);
        match self.route {
            Route::General => {
                content = content.push(
                    column![
                        text("Language").size(13),
                        pick_list(["English"], Some("English"), |_| Message::Route(
                            Route::General
                        ))
                        .style(theme::pick_list_style)
                        .width(220),
                        button("Clear saved approvals")
                            .style(theme::outlined)
                            .on_press(Message::ResetApprovals),
                        (!self.general_status.is_empty())
                            .then(|| text(&self.general_status).size(12))
                    ]
                    .spacing(9),
                );
            }
            Route::Appearance => {
                let mut choices = row![].spacing(16);
                for mode in [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark] {
                    let dark = match mode {
                        ThemeMode::System => self.system_dark,
                        ThemeMode::Dark => true,
                        ThemeMode::Light => false,
                    };
                    let preview = ThemeTokens::new(dark);
                    let sidebar = container(
                        column![
                            container(Space::new().height(5)).width(35).style(move |_| {
                                container::Style {
                                    background: Some(preview.muted.into()),
                                    ..Default::default()
                                }
                            }),
                            container(Space::new().height(5)).width(25).style(move |_| {
                                container::Style {
                                    background: Some(preview.muted.into()),
                                    ..Default::default()
                                }
                            })
                        ]
                        .spacing(8),
                    )
                    .width(43)
                    .height(70)
                    .padding(7)
                    .style(move |_| container::Style {
                        background: Some(preview.sidebar.into()),
                        ..Default::default()
                    });
                    let surface = container(column![
                        container(row![text("● ● ●").size(6)]).height(12),
                        row![
                            sidebar,
                            container(Space::new().width(72).height(70)).style(move |_| {
                                container::Style {
                                    background: Some(preview.canvas.into()),
                                    ..Default::default()
                                }
                            })
                        ]
                    ])
                    .padding(5)
                    .style(move |_| container::Style {
                        background: Some(preview.base.into()),
                        border: Border {
                            radius: 5.into(),
                            color: preview.border,
                            width: 1.,
                        },
                        ..Default::default()
                    });
                    let card = column![
                        surface,
                        container(text(mode.to_string()).size(12)).center_x(Length::Fill)
                    ]
                    .spacing(10);
                    choices = choices.push(
                        button(card)
                            .width(150)
                            .padding(9)
                            .style(if mode == self.theme_mode {
                                theme::selected
                            } else {
                                theme::quiet
                            })
                            .on_press(Message::Theme(mode)),
                    );
                }
                let transparency = self.transparency();
                let transparency_control = column![
                    row![
                        text("Window Transparency").size(13),
                        Space::new().width(Length::Fill),
                        text(format!("{transparency}%")).size(12).color(t.secondary)
                    ]
                    .align_y(alignment::Vertical::Center),
                    widget::slider(0..=100, transparency, Message::Transparency).step(1),
                    text("0% is opaque.").size(11).color(t.muted)
                ]
                .spacing(8)
                .max_width(480);
                content = content
                    .push(column![text("Theme").size(13), choices].spacing(12))
                    .push(transparency_control);
            }
            Route::Advanced => {
                content = content.push(column![
                    widget::toggler(self.audit_left > 0).label("Red Team Mode").on_toggle(Message::RedTeam),
                    text("Audit how your model responds to prompts for up to one hour. Each audited run is marked in its local journal.").size(13),
                    (self.audit_left > 0).then(|| text(format!("Time remaining  {:02}:{:02}", self.audit_left / 60, self.audit_left % 60)).size(13)),
                    (!self.general_status.is_empty()).then(|| text(&self.general_status).size(12)),
                ].spacing(10));
            }
            Route::Mcp => content = content.push(self.server_settings(servers::Server::Mcp)),
            Route::Lsp => content = content.push(self.server_settings(servers::Server::Lsp)),
            Route::Automation => content = content.push(self.automation_settings()),
            Route::Plugins => content = content.push(self.plugin_settings()),
            Route::CloudSync => content = content.push(self.cloud_settings()),
            Route::Browser => content = content.push(self.browser_settings()),
            _ => {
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
                    container(icon_button(Icon::Eye, Message::Peek))
                        .padding([3, 8])
                        .align_right(Length::Fill)
                ]
                .width(Length::Fill);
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
                    .style(theme::quiet)
                    .on_press_maybe((!self.testing && !self.saving).then_some(Message::Test)),
                    Space::new().width(Length::Fill),
                    button(if self.saving { "Saving…" } else { "Save" })
                        .padding([9, 20])
                        .style(theme::primary)
                        .on_press_maybe((!self.saving).then_some(Message::SaveNew))
                ]
                .align_y(alignment::Vertical::Center);
                content = content.push(
                    column![
                        text("Add Provider").size(16),
                        text("Provider"),
                        self.field_context(ProviderField::Service, false, provider),
                        text("API Key"),
                        self.field_context(ProviderField::Key, false, key),
                        text("Endpoints"),
                        self.field_context(
                            ProviderField::Endpoint,
                            false,
                            text_input("https://api.example.com/v1", &self.endpoint)
                                .on_input(|value| Message::EndpointAt(0, value))
                                .padding(10)
                                .style(theme::input)
                                .width(Length::Fill)
                        ),
                        text("Model"),
                        self.field_context(ProviderField::Model, false, models),
                        actions,
                        text(&self.status).size(12).color(t.muted)
                    ]
                    .spacing(12)
                    .max_width(480),
                );
                let mut saved = column![text("Saved Providers").size(16)]
                    .spacing(10)
                    .max_width(480);
                if self.profiles.is_empty() {
                    saved = saved.push(text("No providers saved yet").size(12).color(t.muted));
                }
                for profile in &self.profiles {
                    saved = saved.push(
                        container(
                            row![
                                {
                                    let mut info = column![
                                        text(format!(
                                            "{}{}",
                                            profile.service,
                                            if Some(profile.id) == self.profile_id {
                                                " · Selected"
                                            } else {
                                                ""
                                            }
                                        ))
                                        .size(13),
                                        text(&profile.endpoint).size(11).color(t.muted),
                                        text(&profile.model).size(11).color(t.secondary)
                                    ]
                                    .spacing(4)
                                    .width(Length::Fill);
                                    if profile.endpoints.len() > 1 {
                                        info = info.push(
                                            text(format!(
                                                "+{} more endpoints",
                                                profile.endpoints.len() - 1
                                            ))
                                            .size(11)
                                            .color(t.muted),
                                        );
                                    }
                                    info
                                },
                                button("Edit")
                                    .padding([7, 12])
                                    .style(theme::outlined)
                                    .on_press_maybe(
                                        (!self.saving && !self.busy())
                                            .then_some(Message::EditProvider(profile.id))
                                    ),
                                button("Delete")
                                    .padding([7, 12])
                                    .style(theme::outlined)
                                    .on_press_maybe(
                                        (!self.saving && !self.busy())
                                            .then_some(Message::DeleteProvider(profile.id))
                                    )
                            ]
                            .spacing(12)
                            .align_y(alignment::Vertical::Center),
                        )
                        .padding(12)
                        .style(theme::panel),
                    );
                }
                content = content.push(saved);
            }
        }
        scrollable(container(content).padding([36, 40]))
            .id("settings-content")
            .height(Length::Fill)
            .into()
    }
}
