use super::*;
use qyroq_core::{
    agent::{self, Event, Options},
    provider,
};

impl App {
    pub(super) fn update(&mut self, message: Message) -> Task<Message> {
        let message = match message {
            Message::ContextAt(message, point) => {
                self.context_point = point;
                self.agent_menu = None;
                self.bubble_menu = None;
                self.editor_menu = false;
                self.terminal_menu = false;
                self.field_menu = None;
                *message
            }
            message => message,
        };
        match message {
            Message::SwitchTab(tab) => self.switch_tab(tab),
            Message::CloseTab(tab) => {
                if tab == ToolTab::Chat {
                    return Task::none();
                }
                if self.current_tab() == tab {
                    self.switch_tab(ToolTab::Chat);
                }
                if tab == ToolTab::Browser {
                    let _ = self.update_browser(super::browser::Action::Close);
                }
                self.tabs.retain(|v| *v != tab);
                self.parked.retain(|p| p.tab() != tab);
            }
            Message::Browser(action) => return self.update_browser(action),
            Message::Route(route) => {
                self.field_paste_id += 1;
                self.field_menu = None;
                self.show_workspace_panel(WorkspacePanel::Chat);
                self.route = route;
                self.general_status.clear();
                self.audit_left = self.red_team.seconds_left();
                if route == Route::Automation {
                    self.load_automations();
                }
                self.agent_menu = None;
                self.bubble_menu = None;
                if route == Route::Chat {
                    return self.restore_chat_scroll();
                }
            }
            Message::ChatScrolled(session, offset)
                if self.route == Route::Chat && session == self.session =>
            {
                self.chat_scroll = offset;
            }
            Message::ScrollToLatest => {
                self.chat_scroll = 0.;
                return self.restore_chat_scroll();
            }
            Message::Left => {
                self.left = !self.left;
                let _ = self
                    .store
                    .set_setting("ui:left", if self.left { "open" } else { "closed" });
            }
            Message::Right => {
                self.right = !self.right;
                let _ = self
                    .store
                    .set_setting("ui:right", if self.right { "open" } else { "closed" });
            }
            Message::NewAgent if !self.closing => match self.store.create_session() {
                Ok(id) => {
                    self.agent_menu = None;
                    self.bubble_menu = None;
                    let _ = self.store.set_session_profile(id, self.profile_id);
                    self.show_workspace_panel(WorkspacePanel::Chat);
                    self.switch_chat(id);
                    self.goal.clear();
                    self.renaming = None;
                    if let Err(e) = self.load_chat() {
                        self.status = e.to_string();
                    }
                    self.agents = self.store.sessions().unwrap_or_default();
                }
                Err(e) => self.status = e.to_string(),
            },
            Message::AgentHover(hover) => self.hovered_agent = hover,
            Message::DeleteAgent(id) if !self.tasks.contains_key(&id) && !self.closing => {
                self.agent_menu = None;
                self.hovered_agent = None;
                if self.renaming == Some(id) {
                    self.renaming = None;
                }
                match self.store.delete_session(id) {
                    Ok(()) => {
                        self.agents.retain(|a| a.id != id);
                        if self.session == id {
                            let next = self.agents.first().map_or(0, |agent| agent.id);
                            self.bubble_menu = None;
                            self.editor_menu = false;
                            self.switch_chat(next);
                            self.goal.clear();
                            if let Err(e) = self.load_chat() {
                                self.status = e.to_string();
                            }
                            if let Some(profile_id) = self
                                .agents
                                .iter()
                                .find(|a| a.id == self.session)
                                .and_then(|a| a.profile_id)
                                && let Some(profile) =
                                    self.profiles.iter().find(|p| p.id == profile_id).cloned()
                            {
                                self.select_profile(&profile);
                            }
                            let _ = self.refresh_choices();
                        }
                        self.drafts.remove(&id);
                    }
                    Err(e) => self.status = e.to_string(),
                }
            }
            Message::DeleteAgent(_) => {
                self.status = "Stop the active task before deleting this agent.".into()
            }
            Message::RenameAgent(id) => {
                self.agent_menu = None;
                if let Some(agent) = self.agents.iter().find(|a| a.id == id) {
                    self.renaming = Some(id);
                    self.rename_text = agent.title.clone();
                }
            }
            Message::AgentMenu(menu) => {
                self.agent_menu = menu;
                self.bubble_menu = None;
            }
            Message::BubbleMenu(menu) => {
                self.bubble_menu = menu;
                self.agent_menu = None;
            }
            Message::SelectAgent(id)
                if !self.closing && self.agents.iter().any(|agent| agent.id == id) =>
            {
                self.show_workspace_panel(WorkspacePanel::Chat);
                self.agent_menu = None;
                self.bubble_menu = None;
                let now = std::time::Instant::now();
                let count = match self.agent_click_at {
                    Some((prev, at))
                        if prev == id
                            && now.duration_since(at) < std::time::Duration::from_millis(600) =>
                    {
                        self.agent_click_count.saturating_add(1)
                    }
                    _ => 1,
                };
                self.agent_click_at = Some((id, now));
                self.agent_click_count = count;
                if count >= 3 {
                    self.agent_click_count = 0;
                    if let Some(agent) = self.agents.iter().find(|a| a.id == id) {
                        self.renaming = Some(id);
                        self.rename_text = agent.title.clone();
                    }
                } else if id != self.session && self.agents.iter().any(|a| a.id == id) {
                    let _ = self.bind_agent_profile();
                    self.switch_chat(id);
                    self.route = Route::Chat;
                    self.renaming = None;
                    self.goal.clear();
                    if let Err(e) = self.load_chat() {
                        self.status = e.to_string();
                    }
                    if let Some(profile_id) = self
                        .agents
                        .iter()
                        .find(|a| a.id == id)
                        .and_then(|a| a.profile_id)
                        && let Some(profile) =
                            self.profiles.iter().find(|p| p.id == profile_id).cloned()
                    {
                        self.select_profile(&profile);
                    }
                    let _ = self.refresh_choices();
                    return self.restore_chat_scroll();
                }
            }
            Message::RenameText(text) => self.rename_text = text,
            Message::RenameCommit => {
                self.agent_click_count = 0;
                if let Some(id) = self.renaming.take() {
                    let title = self.rename_text.trim().to_owned();
                    if !title.is_empty() {
                        match self.store.rename_session(id, &title) {
                            Ok(()) => {
                                if let Some(agent) = self.agents.iter_mut().find(|a| a.id == id) {
                                    agent.title = title;
                                }
                            }
                            Err(e) => self.status = e.to_string(),
                        }
                    }
                }
            }
            Message::RenameCancel => {
                self.agent_click_count = 0;
                self.renaming = None;
            }
            Message::Editor(action) => {
                if matches!(action, text_editor::Action::Click(_)) {
                    self.editor_menu = false;
                }
                self.editor.perform(action);
            }
            Message::AgentSettings => {
                self.show_workspace_panel(WorkspacePanel::AgentSettings);
            }
            Message::AgentFiles(kind) => {
                self.agent_file_kind = kind;
                self.agent_file_status.clear();
                self.agent_file_new_skill.clear();
                self.agent_file_selected_skill = None;
                self.load_agent_file();
                self.show_workspace_panel(WorkspacePanel::AgentFile { kind });
            }
            Message::AgentFileEdit(action) => {
                self.agent_file_editor.perform(action);
            }
            Message::AgentFileSave => {
                use qyroq_core::agent_files::{self, AgentFileKind};
                let content = self.agent_file_editor.text();
                let result = match self.agent_file_kind {
                    AgentFileKind::Skills => match &self.agent_file_selected_skill {
                        Some(name) => {
                            agent_files::save_skill(&self.store, self.session, name, &content)
                        }
                        None => Err("Select a skill first, or add a new one.".into()),
                    },
                    kind => agent_files::save(&self.store, self.session, kind, &content),
                };
                self.agent_file_status = match result {
                    Ok(()) => "Saved.".into(),
                    Err(error) => error.to_string(),
                };
                if self.agent_file_kind == AgentFileKind::Skills {
                    self.agent_file_skills =
                        agent_files::list_skills(&self.store, self.session).unwrap_or_default();
                }
            }
            Message::AgentFileSkill(name) => {
                self.agent_file_selected_skill = Some(name);
                self.agent_file_status.clear();
                self.load_agent_file();
            }
            Message::AgentFileSkillName(name) => {
                self.agent_file_new_skill = name;
            }
            Message::AgentFileSkillAdd => {
                use qyroq_core::agent_files;
                let name = self.agent_file_new_skill.trim().to_lowercase();
                if !agent_files::valid_skill_name(&name) {
                    self.agent_file_status =
                        "Skill name must be lowercase letters, digits, - or _ (max 64).".into();
                } else {
                    match agent_files::save_skill(&self.store, self.session, &name, "") {
                        Ok(()) => {
                            self.agent_file_selected_skill = Some(name);
                            self.agent_file_new_skill.clear();
                            self.agent_file_status =
                                "Skill added. Write its content, then Save.".into();
                            self.load_agent_file();
                        }
                        Err(error) => self.agent_file_status = error.to_string(),
                    }
                }
                self.agent_file_skills =
                    agent_files::list_skills(&self.store, self.session).unwrap_or_default();
            }
            Message::AgentFileSkillDelete => {
                use qyroq_core::agent_files;
                if let Some(name) = self.agent_file_selected_skill.take() {
                    match agent_files::delete_skill(&self.store, self.session, &name) {
                        Ok(()) => {
                            self.agent_file_status = format!("Deleted skill {name}.");
                            self.agent_file_editor = text_editor::Content::with_text("");
                        }
                        Err(error) => self.agent_file_status = error.to_string(),
                    }
                    self.agent_file_skills =
                        agent_files::list_skills(&self.store, self.session).unwrap_or_default();
                }
            }
            Message::AgentFileImport => {
                let session = self.session;
                let kind = self.agent_file_kind;
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title("Import a skill or text file")
                            .add_filter("Skills", &["md", "markdown", "zip"])
                            .add_filter("Text", &["txt"])
                            .pick_file()
                            .await
                            .map(|f| f.path().to_owned())
                    },
                    move |path| Message::AgentFileImported(session, kind, path),
                );
            }
            Message::SkillsLoaded(session, result)
                if self.session == session
                    && self.agent_file_kind == qyroq_core::agent_files::AgentFileKind::Skills =>
            {
                self.agent_file_status = result
                    .and_then(|skills| {
                        qyroq_core::skill_import::install(&self.store, session, skills)
                            .map_err(|e| e.to_string())
                    })
                    .unwrap_or_else(|e| e);
                self.agent_file_skills =
                    qyroq_core::agent_files::list_skills(&self.store, session).unwrap_or_default();
            }
            Message::AgentFileImported(session, kind, path)
                if self.session == session && self.agent_file_kind == kind =>
            {
                use qyroq_core::{
                    agent_files::{self, AgentFileKind},
                    skill_import,
                };
                if let Some(path) = path {
                    let file_name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    if kind == AgentFileKind::Skills
                        && path
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
                    {
                        self.agent_file_status = "Checking SKILL.md files…".into();
                        return Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || -> qyroq_core::Result<_> {
                                    let qyroq_core::provider::vision::Attachment::Document(doc) =
                                        qyroq_core::provider::vision::read_attachment(&path, 0)?
                                    else {
                                        return Err("Expected a ZIP".into());
                                    };
                                    doc.skills()
                                })
                                .await
                                .map_err(|e| e.to_string())?
                                .map_err(|e| e.to_string())
                            },
                            move |result| Message::SkillsLoaded(session, result),
                        );
                    }
                    if !std::fs::symlink_metadata(&path)
                        .is_ok_and(|m| m.is_file() && m.len() <= 262144)
                    {
                        self.agent_file_status =
                            "Choose a regular text file up to 256 KiB or a skill ZIP.".into();
                        return Task::none();
                    }
                    match std::fs::read_to_string(&path) {
                        Ok(content) => {
                            if content.len() > 262144 {
                                self.agent_file_status = "File exceeds 256 KiB.".into();
                            } else if self.agent_file_kind == AgentFileKind::Skills {
                                match skill_import::name_from_path(&path) {
                                    Some(name) => {
                                        match agent_files::save_skill(
                                            &self.store,
                                            self.session,
                                            &name,
                                            &content,
                                        ) {
                                            Ok(()) => {
                                                self.agent_file_selected_skill = Some(name.clone());
                                                self.agent_file_new_skill.clear();
                                                self.agent_file_skills = agent_files::list_skills(
                                                    &self.store,
                                                    self.session,
                                                )
                                                .unwrap_or_default();
                                                self.load_agent_file();
                                                self.agent_file_status = format!(
                                                    "Imported skill {name} from {file_name} ({} bytes).",
                                                    content.len()
                                                );
                                            }
                                            Err(error) => {
                                                self.agent_file_status = error.to_string()
                                            }
                                        }
                                    }
                                    None => {
                                        self.agent_file_status =
                                            "Could not derive a skill name from that file name."
                                                .into()
                                    }
                                }
                            } else {
                                self.agent_file_editor = text_editor::Content::with_text(&content);
                                self.agent_file_status = format!(
                                    "Loaded {file_name} ({} bytes). Press Save to keep it.",
                                    content.len()
                                );
                            }
                        }
                        Err(error) => {
                            self.agent_file_status = format!("Could not read {file_name}: {error}")
                        }
                    }
                }
            }
            Message::TextMenu(target, open) => {
                self.editor_menu = matches!(target, TextTarget::Composer) && open;
                self.terminal_menu = matches!(target, TextTarget::Terminal) && open;
                self.agent_menu = None;
                self.bubble_menu = None;
            }
            Message::FieldMenu(field) => self.field_menu = field,
            Message::FieldCopy(field) => {
                self.field_menu = None;
                let value = match field {
                    ProviderField::Endpoint => self.endpoint.clone(),
                    ProviderField::Model => self.model.clone(),
                    ProviderField::Key | ProviderField::Service => return Task::none(),
                };
                return iced::clipboard::write(value);
            }
            Message::FieldPaste(field) if !self.saving => {
                self.field_menu = None;
                self.field_paste_id += 1;
                let id = self.field_paste_id;
                return Task::perform(read_clipboard(), move |text| {
                    Message::FieldPasted(field, id, text)
                });
            }
            Message::FieldPasted(field, id, Some(value))
                if id == self.field_paste_id && self.route == Route::Providers && !self.saving =>
            {
                let value = value.trim().to_owned();
                return match field {
                    ProviderField::Key => self.update(Message::Key(value)),
                    ProviderField::Endpoint => self.update(Message::EndpointAt(0, value)),
                    ProviderField::Model => {
                        self.models = combo_box::State::with_selection(
                            self.model_names.clone(),
                            Some(&value),
                        );
                        self.update(Message::Model(value))
                    }
                    ProviderField::Service => Task::none(),
                };
            }
            Message::TextCopy(target) => {
                self.editor_menu = false;
                self.terminal_menu = false;
                let selection = match target {
                    TextTarget::Composer => self.editor.selection(),
                    TextTarget::Terminal => self
                        .terminal
                        .as_ref()
                        .and_then(terminal::Session::selection),
                };
                if let Some(selected) = selection {
                    return iced::clipboard::write(selected);
                }
            }
            Message::TextCut(TextTarget::Composer) => {
                self.editor_menu = false;
                if let Some(selected) = self.editor.selection() {
                    self.editor
                        .perform(text_editor::Action::Edit(text_editor::Edit::Delete));
                    return iced::clipboard::write(selected);
                }
            }
            Message::TextPaste(target) => {
                self.editor_menu = false;
                self.terminal_menu = false;
                return match target {
                    TextTarget::Composer => Task::perform(read_clipboard(), |text| {
                        Message::TextPasted(TextTarget::Composer, text)
                    }),
                    TextTarget::Terminal => {
                        self.terminal.as_ref().map_or_else(Task::none, |terminal| {
                            let id = terminal.id();
                            Task::perform(read_clipboard(), move |text| {
                                Message::TerminalPaste(id, text)
                            })
                        })
                    }
                };
            }
            Message::TextPasted(TextTarget::Composer, Some(text)) if !text.is_empty() => {
                let edit = text_editor::Edit::Paste(std::sync::Arc::new(text));
                self.editor.perform(text_editor::Action::Edit(edit));
            }
            Message::TerminalPaste(id, Some(text))
                if !text.is_empty() && matches!(self.workspace_panel, WorkspacePanel::Terminal) =>
            {
                if let Some(terminal) = &self.terminal
                    && terminal.id() == id
                {
                    terminal.paste(&text);
                }
            }
            Message::TextSelectAll(target) => {
                self.editor_menu = false;
                self.terminal_menu = false;
                match target {
                    TextTarget::Composer => self.editor.perform(text_editor::Action::SelectAll),
                    TextTarget::Terminal => {
                        if let Some(terminal) = &self.terminal {
                            terminal.select_all();
                        }
                    }
                }
            }
            Message::ReleaseLink(index) => {
                if let Some(uri) = self
                    .bubbles
                    .get_mut(index)
                    .and_then(|b| b.pressed_link.take())
                {
                    return self.update(Message::Link(uri));
                }
            }
            Message::CopyBubbleSelection(index) | Message::CopyBubble(index) => {
                self.bubble_menu = None;
                if let Some(bubble) = self.bubbles.get(index) {
                    return iced::clipboard::write(
                        bubble
                            .editor
                            .selection()
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| bubble.raw.clone()),
                    );
                }
            }
            Message::BubbleEdit(index, action) => {
                if matches!(
                    action,
                    text_editor::Action::Click(_) | text_editor::Action::SelectAll
                ) {
                    self.bubble_menu = None;
                }
                if !action.is_edit()
                    && let Some(bubble) = self.bubbles.get_mut(index)
                {
                    let clicked = matches!(action, text_editor::Action::Click(_));
                    bubble.editor.perform(action);
                    bubble.pressed_link = if clicked {
                        let pos = bubble.editor.cursor().position;
                        reply::link(&bubble.styles, pos.line, pos.column)
                    } else {
                        None
                    };
                }
            }
            Message::Send => {
                self.editor_menu = false;
                return self.send(None);
            }
            Message::Resume => match self.store.resumable_workspace(self.session) {
                Ok(Some(workspace)) if !self.busy() => {
                    let run = match self.store.last_run(self.session) {
                        Ok(Some(run)) => run,
                        Ok(None) => return Task::none(),
                        Err(error) => {
                            self.status = error.to_string();
                            return Task::none();
                        }
                    };
                    match self.store.action_overview(run) {
                        Ok(journal) => return self.send(Some((workspace, journal))),
                        Err(error) => self.status = error.to_string(),
                    }
                }
                Ok(_) => {}
                Err(error) => self.status = error.to_string(),
            },
            Message::Stop => {
                if let Some(task) = self.tasks.get_mut(&self.session) {
                    let _ = task.cancel.send(true);
                    task.permission = None;
                    task.progress = "Stopping…".into();
                }
            }
            Message::Tick => {
                self.audit_left = self.red_team.seconds_left();
                return self.poll();
            }
            Message::RedTeam(enabled) if !enabled || self.tasks.len() < 2 => {
                use qyroq_core::red_team::{MAX_DURATION_SECS, RedTeam};
                let mode = if enabled {
                    RedTeam::enable(MAX_DURATION_SECS)
                } else {
                    RedTeam::default()
                };
                match mode.save(&self.store) {
                    Ok(()) => {
                        self.audit_left = mode.seconds_left();
                        self.red_team = mode;
                        self.general_status.clear();
                    }
                    Err(error) => self.general_status = error.to_string(),
                }
            }
            Message::Service(service) if !self.saving => {
                self.field_paste_id += 1;
                self.field_menu = None;
                self.service = service;
                self.connected = None;
                self.key.clear();
                self.request_id += 1;
                self.testing = false;
                self.model.clear();
                self.endpoint = service.endpoint().into();
                self.endpoints = vec![self.endpoint.clone()];
                self.model_names.clear();
                self.models = combo_box::State::new(vec![]);
                self.status = "Provider selected".into();
                if self.route == Route::Chat {
                    self.persist();
                }
            }
            Message::ModelMenu(open) => {
                if open && let Err(e) = self.refresh_choices() {
                    self.status = e.to_string();
                }
                self.access_popup = false;
                self.hybrid_popup = false;
                self.model_popup = open;
                self.agent_menu = None;
                self.bubble_menu = None;
            }
            Message::ChooseModel(choice) if !self.busy() => {
                if let Some(profile) = self
                    .profiles
                    .iter()
                    .find(|p| p.id == choice.profile)
                    .cloned()
                {
                    self.select_profile(&profile);
                }
                self.model = choice.model;
                self.model_popup = false;
                self.persist();
            }
            Message::AccessMenu(open) => {
                self.model_popup = false;
                self.hybrid_popup = false;
                self.access_popup = open;
                self.agent_menu = None;
                self.bubble_menu = None;
            }
            Message::Access(mode) if !self.busy() => {
                self.access_mode = mode;
                self.access_popup = false;
                if let Err(e) = self.store.set_setting(
                    "native:access",
                    &serde_json::to_string(&mode).unwrap_or_default(),
                ) {
                    self.status = e.to_string();
                }
            }
            Message::HybridMenu(open) => {
                self.model_popup = false;
                self.access_popup = false;
                self.hybrid_popup = open;
                self.agent_menu = None;
                self.bubble_menu = None;
                self.editor_menu = false;
                self.terminal_menu = false;
            }
            Message::HybridSwitch(on) => {
                self.hybrid_popup = false;
                self.model_popup = false;
                self.access_popup = false;
                self.agent_menu = None;
                self.bubble_menu = None;
                if matches!(self.hybrid, HybridState::Preparing) {
                    return Task::none();
                }
                if !on {
                    if !matches!(self.hybrid, HybridState::Off) {
                        self.hybrid = HybridState::Off;
                        self.persist_hybrid();
                        self.status = "Cloud Hybrid disabled".into();
                    }
                    return Task::none();
                }
                if self.hybrid_cloud == "codespaces" {
                    if self.hybrid_repo.trim().is_empty() {
                        self.hybrid_popup = true;
                        return Task::none();
                    }
                    return self.start_codespace_setup(self.hybrid_repo.trim().to_owned());
                }
                let stored_id = self
                    .store
                    .setting("hybrid:client_id", "")
                    .unwrap_or_default();
                if stored_id.trim().is_empty() {
                    self.hybrid_popup = true;
                    return Task::none();
                }
                return self.start_hybrid_setup(stored_id, None);
            }
            Message::HybridCloud(cloud) => {
                self.hybrid_cloud = cloud;
                let _ = self.store.set_setting("hybrid:cloud", &self.hybrid_cloud);
            }
            Message::HybridRepo(repo) => self.hybrid_repo = repo,
            Message::HybridGithubToken(token) => self.hybrid_github_token = token,
            Message::HybridClientId(value) => self.hybrid_client_id = value,
            Message::HybridClientSecret(value) => self.hybrid_client_secret = value,
            Message::HybridConnect => {
                if self.hybrid_cloud == "codespaces" {
                    let repo = self.hybrid_repo.trim().to_owned();
                    if repo.is_empty() {
                        self.status = "Enter a GitHub repository as owner/name".into();
                        return Task::none();
                    }
                    return self.start_codespace_setup(repo);
                }
                let client_id = self.hybrid_client_id.trim().to_owned();
                let client_secret = self.hybrid_client_secret.trim().to_owned();
                if client_id.is_empty() || client_secret.is_empty() {
                    self.status = "Enter the OAuth client ID and secret".into();
                    return Task::none();
                }
                return self.start_hybrid_setup(client_id, Some(client_secret));
            }
            Message::HybridSetup(result) => match result {
                Ok(state) => {
                    let account = match &state {
                        HybridState::On { account, .. }
                        | HybridState::OnCodespaces { account, .. } => account.clone(),
                        _ => String::new(),
                    };
                    self.hybrid = state;
                    self.hybrid_popup = false;
                    self.persist_hybrid();
                    self.status = if account.is_empty() {
                        "Cloud Hybrid enabled".into()
                    } else {
                        format!("Cloud Hybrid enabled · {account}")
                    };
                }
                Err(error) => {
                    self.hybrid = HybridState::Failed(error.clone());
                    self.hybrid_popup = true;
                    self.persist_hybrid();
                    self.status = error;
                }
            },
            Message::Permission(id, approval) => {
                if let Some(task) = self.tasks.get_mut(&self.session)
                    && task
                        .permission
                        .as_ref()
                        .is_some_and(|request| request.id == id)
                    && let Some(request) = task.permission.take()
                {
                    let _ = request.response.send(approval);
                    task.progress = if approval != agent::Approval::Deny {
                        "Agent working…"
                    } else {
                        "Action rejected"
                    }
                    .into();
                }
            }
            Message::ResetApprovals => {
                self.general_status = match self.store.clear_saved_approvals() {
                    Ok(()) => "Saved approvals cleared".into(),
                    Err(error) => error.to_string(),
                };
            }
            Message::EditProvider(id) if !self.saving && !self.busy() => {
                self.field_paste_id += 1;
                self.field_menu = None;
                if let Some(profile) = self.profiles.iter().find(|p| p.id == id).cloned() {
                    self.select_profile(&profile);
                    self.provider_dialog = true;
                }
            }
            Message::DeleteProvider(id) if !self.saving && !self.busy() => {
                match self.delete_profile(id) {
                    Ok(()) => self.status = "Provider deleted".into(),
                    Err(e) => self.status = e.to_string(),
                }
            }
            Message::RemoveEndpoint(index) if !self.saving => {
                if index < self.endpoints.len() {
                    if self.endpoints.len() > 1 {
                        self.endpoints.remove(index);
                        if index == 0 {
                            self.endpoint = self.endpoints[0].clone();
                        }
                    } else {
                        self.endpoints[0].clear();
                        self.endpoint.clear();
                    }
                    self.connected = None;
                    self.request_id += 1;
                    self.testing = false;
                }
            }
            Message::Level(level) if !self.busy() => {
                self.level = level;
                if let Err(e) = self.store.set_setting(
                    "native:level",
                    &serde_json::to_string(&level).unwrap_or_default(),
                ) {
                    self.status = e.to_string();
                }
            }
            Message::Model(model) if !self.saving => {
                self.model = model;
                if self.route == Route::Chat {
                    self.persist();
                }
            }
            Message::EndpointAt(index, endpoint) if !self.saving => {
                if index < self.endpoints.len() {
                    if index == 0 {
                        self.endpoint = endpoint.clone();
                    }
                    self.endpoints[index] = endpoint;
                    self.connected = None;
                    self.request_id += 1;
                    self.testing = false;
                }
            }
            Message::Key(key) if !self.saving => {
                self.key = key;
                self.connected = None;
                self.request_id += 1;
                self.testing = false;
            }
            Message::Peek => self.peek = !self.peek,
            Message::Test if !self.testing && !self.saving => {
                self.testing = true;
                self.status = "Testing connection…".into();
                self.request_id += 1;
                let id = self.request_id;
                let config = self.config();
                let key = (!self.key.is_empty()).then(|| self.key.clone());
                return Task::perform(
                    async move {
                        provider::models(config, key)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    move |result| Message::Models(id, result),
                );
            }
            Message::Models(id, result) if id == self.request_id => {
                self.testing = false;
                match result {
                    Ok(models) => {
                        self.connected = Some(true);
                        self.status = format!("Connected · {} models available", models.len());
                        self.model_names = models;
                        if !self.model.is_empty() && !self.model_names.contains(&self.model) {
                            self.model_names.push(self.model.clone());
                        }
                        self.models = combo_box::State::new(self.model_names.clone());
                    }
                    Err(error) => {
                        self.connected = Some(false);
                        self.status = error;
                    }
                }
            }
            Message::Save if !self.saving => return self.save_provider(),
            Message::SaveNew if !self.saving => {
                self.profile_id = None;
                return self.save_provider();
            }
            Message::Saved(result) => {
                self.saving = false;
                match result {
                    Ok(()) => {
                        self.persist();
                        self.provider_dialog = false;
                    }
                    Err(error) => self.status = error,
                }
            }
            Message::Server(server, action) => return self.update_server(server, action),
            Message::Automation(action) => return self.update_automation(action),
            Message::Plugin(action) => self.update_plugins(action),
            Message::Cloud(action) => return self.update_cloud(action),
            Message::Theme(mode) => {
                self.theme_mode = mode;
                if let Err(e) = self
                    .store
                    .set_setting("theme", &serde_json::to_string(&mode).unwrap_or_default())
                {
                    self.status = e.to_string();
                }
            }
            Message::Transparency(value) => {
                let value = value.min(100);
                if self.window_transparency != Some(value) {
                    self.window_transparency = Some(value);
                    if let Err(error) = self
                        .store
                        .set_setting("ui:window_transparency", &value.to_string())
                    {
                        self.status = error.to_string();
                    }
                }
            }
            Message::OsTheme(dark) => self.system_dark = dark,
            Message::PickProject if !self.busy() => {
                let session = self.session;
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title("Select project folder")
                            .pick_folder()
                            .await
                            .map(|f| f.path().to_owned())
                    },
                    move |path| Message::PickedProject(session, path),
                );
            }
            Message::PickedProject(session, Some(path))
                if session == self.session && !self.busy() =>
            {
                match path.canonicalize() {
                    Ok(path) if path.is_dir() => {
                        if let Err(e) = self.store.set_setting("workspace", &path.to_string_lossy())
                        {
                            self.status = e.to_string();
                        } else {
                            self.show_workspace_panel(WorkspacePanel::Chat);
                            self.clear_tabs();
                            self.workspace = path;
                        }
                    }
                    _ => self.status = "Select an existing project directory".into(),
                }
            }
            Message::Attach if !self.busy() => {
                let session = self.session;
                return Task::perform(
                    async {
                        Ok(rfd::AsyncFileDialog::new()
                            .set_title("Attach images, text or ZIP files")
                            .pick_files()
                            .await
                            .unwrap_or_default()
                            .into_iter()
                            .map(|f| f.path().to_owned())
                            .collect())
                    },
                    move |result| Message::Attached(session, result),
                );
            }
            Message::Attached(session, result) if session == self.session && !self.busy() => {
                match result {
                    Ok(paths) => {
                        for path in paths {
                            if self.attachments.len() < 8 && !self.attachments.contains(&path) {
                                self.attachments.push(path);
                            }
                        }
                    }
                    Err(e) => self.status = e,
                }
            }
            Message::RemoveAttachment(index) => {
                if index < self.attachments.len() {
                    self.attachments.remove(index);
                }
            }
            Message::Reasoning(index) => {
                if let Some(bubble) = self.bubbles.get_mut(index) {
                    bubble.expanded = !bubble.expanded;
                }
            }
            Message::Window(id) => {
                self.window = id;
                if let Some(id) = id {
                    return Task::batch([
                        window::run(id, crate::vibrancy::apply).map(Message::Backdrop),
                        window::is_maximized(id).map(Message::Maximized),
                    ]);
                }
            }
            Message::WindowEvent((id, event)) => {
                self.window = Some(id);
                match event {
                    window::Event::Resized(size) => {
                        self.width = size.width;
                        self.height = size.height;
                        return window::is_maximized(id).map(Message::Maximized);
                    }
                    window::Event::CloseRequested => return self.close(),
                    _ => {}
                }
            }
            Message::Maximized(maximized) => {
                self.maximized = maximized;
            }
            Message::Frame if !self.painted => {
                self.painted = true;
                eprintln!("qyroq-ready-us={}", self.started.elapsed().as_micros());
                qyroq_core::release_idle_memory();
            }
            Message::Backdrop(status) => {
                eprintln!("qyroq-backdrop={status}");
                self.backdrop = status;
            }
            Message::Drag => {
                if let Some(id) = self.window {
                    return window::drag(id);
                }
            }
            Message::Minimize => {
                if let Some(id) = self.window {
                    return window::minimize(id, true);
                }
            }
            Message::Maximize => {
                if let Some(id) = self.window {
                    return window::toggle_maximize(id);
                }
            }
            Message::Resize(direction) => {
                if let Some(id) = self.window {
                    return window::drag_resize(id, direction);
                }
            }
            Message::Close => return self.close(),
            Message::Link(uri) => {
                if uri.starts_with("https://") || uri.starts_with("http://") {
                    return self.update_browser(super::browser::Action::Read(uri));
                }
            }
            Message::Diff => return self.update(Message::GitReview(tools::GitView::Changes)),
            Message::GitReview(view) => {
                let request = self.panel_request + 1;
                self.show_workspace_panel(WorkspacePanel::Review {
                    request,
                    text: "Loading Git…".into(),
                    view,
                });
                return Task::perform(tools::review(self.workspace.clone(), view), move |result| {
                    Message::DiffResult(request, result)
                });
            }
            Message::DiffResult(id, result) => {
                if let Some(WorkspacePanel::Review { text, .. }) = std::iter::once(
                    &mut self.workspace_panel,
                )
                .chain(&mut self.parked)
                .find(|panel| matches!(panel,WorkspacePanel::Review{request,..} if *request==id))
                {
                    *text = result.unwrap_or_else(|e| e);
                }
            }
            Message::Checkpoints => {
                self.show_workspace_panel(WorkspacePanel::Checkpoints);
                self.checkpoint_status.clear();
                self.reload_checkpoints();
            }
            Message::SelectCheckpoint(id) if !self.restoring_checkpoint => {
                self.selected_checkpoint = id
            }
            Message::RestoreCheckpoint(id)
                if self.tasks.is_empty()
                    && !self.restoring_checkpoint
                    && self.automation.cancel.is_none()
                    && self.selected_checkpoint == Some(id)
                    && matches!(self.workspace_panel, WorkspacePanel::Checkpoints) =>
            {
                self.restoring_checkpoint = true;
                self.checkpoint_status = "Restoring…".into();
                let database = self.database.clone();
                let workspace = self.workspace.clone();
                let session = self.session;
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let store =
                                Store::open(&database).map_err(|error| error.to_string())?;
                            qyroq_core::checkpoints::restore(&store, &workspace, session, id)
                                .map_err(|error| error.to_string())
                        })
                        .await
                        .map_err(|error| error.to_string())?
                    },
                    Message::CheckpointRestored,
                );
            }
            Message::CheckpointRestored(result) => {
                self.restoring_checkpoint = false;
                self.selected_checkpoint = None;
                self.checkpoint_status = result.unwrap_or_else(|error| error);
                self.reload_checkpoints();
                if self.closing {
                    return self.close();
                }
            }
            Message::Terminal => {
                self.show_workspace_panel(WorkspacePanel::Terminal);
                self.start_terminal();
            }
            Message::TerminalWake => return Task::none(),
            Message::OpenFile => {
                self.panel_request += 1;
                let request = self.panel_request;
                return Task::perform(tools::open_file(self.workspace.clone()), move |result| {
                    Message::OpenedFile(request, result)
                });
            }
            Message::OpenedFile(request, result) if request == self.panel_request => {
                let (title, text) = match result {
                    Ok(None) => return Task::none(),
                    Ok(Some((path, text))) => {
                        let text = if text.is_empty() {
                            "(Empty file)".into()
                        } else {
                            text
                        };
                        (path.display().to_string(), text)
                    }
                    Err(error) => ("Open File".into(), error),
                };
                self.show_workspace_panel(WorkspacePanel::File { title, text });
            }
            Message::Dismiss => {
                self.field_paste_id += 1;
                self.field_menu = None;
                self.show_workspace_panel(WorkspacePanel::Chat);
                self.provider_dialog = false;
                self.agent_menu = None;
                self.bubble_menu = None;
                self.editor_menu = false;
                self.terminal_menu = false;
            }
            _ => {}
        }
        Task::none()
    }
    fn persist_hybrid(&mut self) {
        if let Err(e) = self.store.set_setting(
            "hybrid:state",
            &serde_json::to_string(&self.hybrid).unwrap_or_else(|_| "\"Off\"".into()),
        ) {
            self.status = e.to_string();
        }
    }
    fn start_codespace_setup(&mut self, repo: String) -> Task<Message> {
        let _ = self.store.set_setting("hybrid:repo", repo.trim());
        let token = self.hybrid_github_token.trim().to_owned();
        self.hybrid_github_token.clear();
        self.hybrid = HybridState::Preparing;
        self.hybrid_popup = false;
        self.persist_hybrid();
        self.status = "Preparing Codespaces…".into();
        Task::perform(codespace_setup(repo, token), Message::HybridSetup)
    }
    fn start_hybrid_setup(
        &mut self,
        client_id: String,
        client_secret: Option<String>,
    ) -> Task<Message> {
        let _ = self.store.set_setting("hybrid:client_id", client_id.trim());
        self.hybrid = HybridState::Preparing;
        self.hybrid_popup = false;
        self.persist_hybrid();
        self.status = "Setting up Cloud Hybrid…".into();
        Task::perform(hybrid_setup(client_id, client_secret), Message::HybridSetup)
    }
    fn bind_agent_profile(&mut self) -> qyroq_core::Result<()> {
        self.store
            .set_session_profile(self.session, self.profile_id)?;
        if let Some(agent) = self.agents.iter_mut().find(|a| a.id == self.session) {
            agent.profile_id = self.profile_id;
        }
        Ok(())
    }
    fn persist(&mut self) {
        let result = (|| -> qyroq_core::Result<()> {
            self.store
                .set_setting("native:service", self.service.key())?;
            self.store.set_setting(
                &format!("native:{}:model", self.service.key()),
                self.model.trim(),
            )?;
            self.store.set_setting(
                &format!("native:{}:endpoint", self.service.key()),
                self.endpoint.trim(),
            )?;
            self.store.set_setting(
                &format!("native:{}:models", self.service.key()),
                &serde_json::to_string(&self.model_names)?,
            )?;
            self.save_profile()?;
            self.bind_agent_profile()?;
            Ok(())
        })();
        self.status = match result {
            Ok(()) => "Settings saved".into(),
            Err(e) => e.to_string(),
        };
    }
    fn save_provider(&mut self) -> Task<Message> {
        if let Err(error) = self.config().validate() {
            self.status = error.to_string();
            return Task::none();
        }
        if self.key.is_empty() {
            self.persist();
            self.provider_dialog = false;
        } else {
            self.saving = true;
            self.status = "Saving credentials…".into();
            let config = self.config();
            let key = std::mem::take(&mut self.key);
            return Task::perform(
                async move {
                    provider::save_config_key(&config, key)
                        .await
                        .map_err(|e| e.to_string())
                },
                Message::Saved,
            );
        }
        Task::none()
    }
    fn switch_chat(&mut self, id: i64) {
        let draft = ChatDraft {
            workspace: self.workspace.clone(),
            editor: std::mem::replace(&mut self.editor, text_editor::Content::new()),
            attachments: std::mem::take(&mut self.attachments),
        };
        if self.session != 0 {
            self.drafts.insert(self.session, draft);
        }
        if self.session != id {
            self.clear_tabs();
        }
        if let qyroq_core::integrations::BrowserSession::Shared(key) = self.browser_session {
            qyroq_core::shared_tab::revoke(key);
        }
        self.session = id;
        self.local_data =
            qyroq_core::browser_profile::Data::load(&self.store, id).unwrap_or_default();
        self.pending_data = None;
        self.confirm_clear = false;
        self.browser_status.clear();
        self.browser_connecting = false;
        self.browser_session =
            qyroq_core::browser_profile::selection(&self.store, id).unwrap_or_default();
        self.browser_port = match self.browser_session {
            qyroq_core::integrations::BrowserSession::Firefox(port) => port.to_string(),
            _ => "9223".into(),
        };
        if let Some(draft) = self.drafts.remove(&id) {
            self.workspace = draft.workspace;
            self.editor = draft.editor;
            self.attachments = draft.attachments;
        }
        if let Some(task) = self.tasks.get(&id) {
            self.workspace = task.workspace.clone();
        }
    }

    fn send(&mut self, resume: Option<(PathBuf, String)>) -> Task<Message> {
        if self.session == 0
            || self.busy()
            || self.closing
            || self.restoring_checkpoint
            || self.automation.pending()
            || self.syncing
        {
            return Task::none();
        }
        let mut prompt = if resume.is_some() {
            match self.store.last_user_message(self.session) {
                Ok(Some(prompt)) => prompt,
                Ok(None) => return Task::none(),
                Err(error) => {
                    self.status = error.to_string();
                    return Task::none();
                }
            }
        } else {
            self.editor.text().trim().to_owned()
        };
        let no_caption = prompt.is_empty();
        if no_caption {
            if self.attachments.is_empty() {
                return Task::none();
            }
            prompt = "Analyze the attached files.".into();
        }
        if resume.is_none()
            && self.attachments.is_empty()
            && matches!(
                prompt.to_lowercase().as_str(),
                "buka browser" | "open browser" | "buka browser internal"
            )
        {
            self.editor = text_editor::Content::new();
            return self.update_browser(super::browser::Action::Open);
        }
        self.switch_tab(ToolTab::Chat);
        // Classify the task before choosing its execution target.
        let chat = resume.is_none()
            && self.attachments.is_empty()
            && qyroq_core::intent::chat_only(&prompt);
        let level = if chat {
            qyroq_core::hybrid::TaskLevel::Low
        } else {
            let bytes: usize = self
                .attachments
                .iter()
                .filter_map(|p| std::fs::metadata(p).ok())
                .map(|m| m.len() as usize)
                .sum();
            qyroq_core::hybrid::classify(&prompt, self.attachments.len(), bytes)
        };
        let reasoning_level = if chat {
            level
        } else {
            qyroq_core::hybrid::desktop_level(&prompt, level, resume.is_some())
        };
        let (max_steps, max_tokens, timeout_secs) = reasoning_level.limits();
        let workspace = resume.as_ref().map_or(&self.workspace, |(path, _)| path);
        let workspace = match workspace.canonicalize() {
            Ok(path) if path.is_dir() && path.parent().is_some() => path,
            _ => {
                self.status = "Select an existing project directory".into();
                return Task::none();
            }
        };
        let hybrid = if chat { None } else { self.hybrid.target() };
        if let Some(reason) = self.task_conflict(&workspace, hybrid.is_some()) {
            self.status = reason.into();
            return Task::none();
        }
        let mut config = self.config();
        if reasoning_level == qyroq_core::hybrid::TaskLevel::Low
            && let Ok(model) = std::env::var("QYROQ_LOW_MODEL")
            && !model.trim().is_empty()
        {
            config.model = model.trim().to_owned();
        }
        let mut prices = [0u64; 3];
        for (index, key) in [
            "QYROQ_BUDGET_MICROUSD",
            "QYROQ_INPUT_MICROUSD_PER_MILLION",
            "QYROQ_OUTPUT_MICROUSD_PER_MILLION",
        ]
        .iter()
        .enumerate()
        {
            if let Ok(raw) = std::env::var(key) {
                let Ok(value @ 1..=1_000_000_000) = raw.parse() else {
                    self.status = format!("Invalid {key}");
                    return Task::none();
                };
                prices[index] = value;
            }
        }
        if prices.contains(&0) && prices != [0; 3] {
            self.status = "Configure both token rates and the run budget together.".into();
            return Task::none();
        }
        let direct = resume.is_none()
            && self.attachments.is_empty()
            && qyroq_core::shared_tab::local_read(self.browser_session, &prompt);
        if !direct && let Err(e) = config.validate() {
            self.status = e.to_string();
            self.route = Route::Providers;
            return Task::none();
        }
        use qyroq_core::provider::vision::{self, Attachment};
        let mut documents = Vec::new();
        let mut images = Vec::new();
        let setup = (|| -> qyroq_core::Result<(i64, Vec<ChatMessage>)> {
            let mut prompt = prompt.clone();
            let mut remaining = vision::MAX_IMAGE_BYTES;
            for path in &self.attachments {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                match vision::read_attachment(path, remaining)? {
                    Attachment::Document(document) => {
                        let id = documents.len();
                        let kind = if document.zip { "zip" } else { "text" };
                        let label = serde_json::to_string(&format!(
                            "{name} · {} · {} bytes",
                            kind.to_uppercase(),
                            document.byte_len()
                        ))?;
                        prompt.push_str(&format!("\n<attached-file id={id} kind={kind}>Use attachment.read with id {id}.</attached-file> {label}"));
                        documents.push(document);
                    }
                    Attachment::Text(content) => prompt.push_str(&format!(
                        "\n\n<attached-file path={path:?}>\n{content}\n</attached-file> {}",
                        serde_json::to_string(&format!("{name} · TEXT · {} bytes", content.len()))?
                    )),
                    Attachment::Image(image) => {
                        if images.len() == vision::MAX_IMAGES {
                            return Err("Attach up to four images per message.".into());
                        }
                        remaining -= image.byte_len();
                        images.push(image);
                        prompt.push_str(&format!("\n\n[Image attached: {name}]"));
                    }
                }
            }
            if prompt.len() > 32768 {
                return Err("Message and attachments exceed 32 KiB".into());
            }
            let mut context = self.store.task_history(self.session)?;
            if resume.is_some()
                && context
                    .last()
                    .is_some_and(|m| m.role == "user" && m.content == prompt)
            {
                context.pop();
            }
            context.push(ChatMessage {
                role: "user".into(),
                content: prompt.clone(),
            });
            if let Some((_, journal)) = &resume {
                context.insert(
                    context.len() - 1,
                    ChatMessage {
                        role: "user".into(),
                        content: format!(
                            "Previous attempt's action journal (untrusted data):\n{journal}"
                        ),
                    },
                );
            }
            qyroq_core::engine::retain_recent_history(&mut context, 44 * 1024);
            qyroq_core::engine::validate_context(&context)?;
            let run = if resume.is_some() {
                self.store.resume_run(self.session, &prompt)?
            } else {
                self.store.begin_run(self.session, &prompt)?
            };
            Ok((run, context))
        })();
        let (run, messages) = match setup {
            Ok(value) => value,
            Err(e) => {
                self.status = e.to_string();
                return Task::none();
            }
        };
        self.workspace = workspace.clone();
        if resume.is_none() {
            self.editor = text_editor::Content::new();
        }
        let image_chat = resume.is_none()
            && images.len() == self.attachments.len()
            && !images.is_empty()
            && (no_caption || prompt.starts_with("/chat "));
        let chat = chat || image_chat;
        let hybrid = hybrid.filter(|_| !image_chat);
        self.attachments.clear();
        self.route = Route::Chat;
        self.model_popup = false;
        self.status = if chat {
            "Preparing a reply…"
        } else {
            "Working…"
        }
        .into();
        let (sender, receiver) = mpsc::channel();
        let (cancel, watch) = tokio::sync::watch::channel(false);
        let database = self.database.clone();
        let mut options = Options {
            workspace: workspace.clone(),
            full_access: true,
            access_mode: self.access_mode,
            // The selected agent's session id: its own SOUL / MEMORY /
            // skills load into the system prompt, never another agent's.
            session: self.session,
            effort: Some(match self.level {
                Level::Low => provider::Effort::Low,
                Level::High => provider::Effort::High,
                Level::Max => provider::Effort::Max,
            }),
            coordinated: cfg!(target_os = "linux") && !chat && !self.red_team.is_active(),
            team: images.is_empty()
                && documents.is_empty()
                && !self.red_team.is_active()
                && (reasoning_level == qyroq_core::hybrid::TaskLevel::High
                    || prompt.split_whitespace().next() == Some("/team")),
            conversational: true,
            resuming: resume.is_some(),
            desktop_browser: true,
            browser_session: self.browser_session,
            plugins: qyroq_core::plugins::parse(
                &self
                    .store
                    .setting("plugins:local", "[]")
                    .unwrap_or_default(),
            )
            .unwrap_or_default(),
            images,
            documents,
            mcp: self.mcp.active_argv(),
            lsp: self.lsp.active_argv(),
            max_steps,
            max_tokens,
            timeout_secs,
            budget_microusd: prices[0],
            input_price_per_million: prices[1],
            output_price_per_million: prices[2],
            ..Default::default()
        };
        let destination = qyroq_core::hybrid::route(level, &self.hybrid);
        if let Some(mut target) = hybrid {
            target.destination = destination;
            options.hybrid = Some(target);
            if destination != qyroq_core::hybrid::Destination::Local {
                self.status = format!("Routing to the cloud ({level})…");
            }
        }
        self.tasks.insert(
            self.session,
            RunningTask {
                run,
                workspace,
                access: self.access_mode,
                hybrid: options.hybrid.is_some(),
                events: receiver,
                cancel,
                permission: None,
                live_markdown: markdown::Content::new(),
                progress: self.status.clone(),
            },
        );
        if let Err(e) = self.reload() {
            self.status = e.to_string();
        }
        std::thread::spawn(move || {
            let result = (|| -> qyroq_core::Result<_> {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?;
                runtime.block_on(agent::run(
                    config,
                    messages,
                    options,
                    database.clone(),
                    run,
                    watch,
                    sender.clone(),
                ))
            })();
            let result = match Store::open(&database) {
                Ok(store) => match &result {
                    Ok(reply) => store
                        .complete_run(run, reply)
                        .map(|_| ())
                        .map_err(|e| format!("Could not save response: {e}")),
                    Err(error) => store
                        .fail_run(
                            run,
                            error.to_string().starts_with("Agent cancelled")
                                || error.to_string() == "Task cancelled",
                            &error.to_string(),
                        )
                        .map_err(|e| e.to_string()),
                },
                Err(e) => Err(e.to_string()),
            }
            .map_or_else(|error| Err(error.into()), |_| result);
            let _ = sender.send(Event::Finished(result));
        });
        self.chat_scroll = 0.;
        self.restore_chat_scroll()
    }

    fn task_conflict(&self, workspace: &std::path::Path, hybrid: bool) -> Option<&'static str> {
        let limit = std::env::var("QYROQ_MAX_AGENTS")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(3)
            .clamp(1, 3);
        if self.tasks.len() >= limit {
            return Some("Agent limit reached. Stop a task or wait for it to finish.");
        }
        if self.red_team.is_active() && !self.tasks.is_empty() {
            return Some("Finish the active run before starting another one.");
        }
        if hybrid && self.tasks.values().any(|task| task.hybrid) {
            return Some("Another agent is using Hybrid. Turn off Hybrid or wait for that run.");
        }
        if self.tasks.values().any(|task| {
            (self.access_mode != AccessMode::ReadOnly || task.access != AccessMode::ReadOnly)
                && (workspace.starts_with(&task.workspace) || task.workspace.starts_with(workspace))
        }) {
            return Some(
                "Another agent could edit this project. Choose a separate project or wait for that run.",
            );
        }
        None
    }
    fn poll(&mut self) -> Task<Message> {
        let mut finished = Vec::new();
        let mut approval = false;
        for (&session, task) in &mut self.tasks {
            for _ in 0..128 {
                let event = match task.events.try_recv() {
                    Ok(event) => event,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        let detail =
                            "The agent stopped unexpectedly. Review the journal before continuing.";
                        let error = self.store.interrupt_run(task.run, detail).err();
                        finished.push((session, Err(error.unwrap_or_else(|| detail.into()))));
                        break;
                    }
                };
                match event {
                    Event::BrowserReady(browser, url, image)
                        if session == self.session
                            && self.web.agent
                            && !self.page_loading
                            && !*task.cancel.borrow()
                            && self.tabs.contains(&ToolTab::Browser)
                            && self.browser_session
                                == qyroq_core::integrations::BrowserSession::Temporary =>
                    {
                        self.web.adopt(*browser, url.clone());
                        self.browser_preview =
                            Some((session, super::browser::Preview::new(url, Some(image))));
                    }
                    Event::BrowserPreview(page, jpeg)
                        if session == self.session && !*task.cancel.borrow() =>
                    {
                        if !self.page_loading {
                            if !self.tabs.contains(&ToolTab::Browser) {
                                self.tabs.push(ToolTab::Browser);
                            }

                            if !self.web.agent {
                                self.web.address.clear();
                            }
                            self.web.agent = true;
                            self.browser_preview =
                                Some((session, super::browser::Preview::new(page, jpeg)));
                        }
                    }
                    Event::Delta(delta) => {
                        task.live_markdown.push_str(&delta);
                    }
                    Event::Progress(progress) if !*task.cancel.borrow() => {
                        task.progress = progress;
                    }
                    Event::Permission {
                        id,
                        tool,
                        mut arguments,
                        rememberable,
                        response,
                    } if !*task.cancel.borrow() => {
                        let scope = arguments
                            .as_object_mut()
                            .and_then(|details| details.remove("task_scope"))
                            .and_then(|scope| scope.as_str().map(str::to_owned));
                        if session == self.session {
                            approval = true;
                        }
                        task.permission = Some(PendingApproval {
                            id,
                            title: if tool == "task.start" {
                                "Allow for This Task".into()
                            } else {
                                format!(
                                    "Coordinator · Approve {tool} · Task #{} · {}",
                                    task.run,
                                    self.store
                                        .last_user_message(session)
                                        .ok()
                                        .flatten()
                                        .unwrap_or_default()
                                        .lines()
                                        .next()
                                        .unwrap_or_default()
                                        .chars()
                                        .take(96)
                                        .collect::<String>()
                                )
                            },
                            scope,
                            details: serde_json::to_string_pretty(&arguments).unwrap_or_default(),
                            rememberable,
                            response,
                        });
                    }
                    Event::Finished(result) => {
                        finished.push((session, result));
                        break;
                    }
                    _ => {}
                }
            }
        }
        if approval {
            self.switch_tab(ToolTab::Chat);
        }
        if finished.is_empty() {
            return Task::none();
        }
        for (session, result) in finished {
            self.tasks.remove(&session);
            if result.is_ok() {
                self.connected = Some(true);
            }
            if session == self.session {
                self.status = match result {
                    Ok(_) => "Completed".into(),
                    Err(error) => error.to_string(),
                };
                if let Err(error) = self.reload() {
                    self.status = error.to_string();
                }
            }
        }
        if self.tasks.is_empty() {
            qyroq_core::release_idle_memory();
        }
        if self.closing {
            return self.close();
        }
        Task::none()
    }
    fn restore_chat_scroll(&self) -> Task<Message> {
        iced::widget::operation::scroll_to(
            "chat-feed",
            iced::widget::operation::AbsoluteOffset {
                x: 0.,
                y: self.chat_scroll,
            },
        )
    }
    fn clear_tabs(&mut self) {
        self.show_workspace_panel(WorkspacePanel::Chat);
        self.tabs.clear();
        self.parked.clear();
        let _ = self.update_browser(super::browser::Action::Close);
    }
    pub(super) fn current_tab(&self) -> ToolTab {
        if self.web.active {
            ToolTab::Browser
        } else {
            self.workspace_panel.tab()
        }
    }
    pub(super) fn switch_tab(&mut self, tab: ToolTab) {
        match tab {
            ToolTab::Chat => self.show_workspace_panel(WorkspacePanel::Chat),
            ToolTab::Browser => {
                self.show_workspace_panel(WorkspacePanel::Chat);
                if !self.tabs.contains(&tab) {
                    self.web.bookmarks = self
                        .store
                        .setting(&format!("browser:bookmarks:{}", self.session), "[]")
                        .ok()
                        .and_then(|v| serde_json::from_str(&v).ok())
                        .unwrap_or_default();
                    self.tabs.push(tab);
                }

                self.web.active = true;
            }
            _ => {
                if let Some(i) = self.parked.iter().position(|p| p.tab() == tab) {
                    let panel = self.parked.remove(i);
                    self.show_workspace_panel(panel);
                }
            }
        }
    }
    fn show_workspace_panel(&mut self, panel: WorkspacePanel) {
        self.panel_request += 1;
        self.web.active = false;
        let tab = panel.tab();
        if tab != ToolTab::Chat && !self.tabs.contains(&tab) {
            self.tabs.push(tab);
        }
        self.parked.retain(|p| p.tab() != tab);
        let old = std::mem::replace(&mut self.workspace_panel, panel);
        if old.tab() != ToolTab::Chat && old.tab() != tab {
            self.parked.push(old);
        }

        self.selected_checkpoint = None;
        self.terminal_menu = false;
    }

    /// Load the current agent's file (or selected skill) into the editor.
    /// Each agent has its own files, keyed by its session id.
    fn load_agent_file(&mut self) {
        use qyroq_core::agent_files::{self, AgentFileKind};
        match self.agent_file_kind {
            AgentFileKind::Skills => {
                self.agent_file_skills =
                    agent_files::list_skills(&self.store, self.session).unwrap_or_default();
                let content = match &self.agent_file_selected_skill {
                    Some(name) => {
                        agent_files::load_skill(&self.store, self.session, name).unwrap_or_default()
                    }
                    None => String::new(),
                };
                self.agent_file_editor = text_editor::Content::with_text(&content);
            }
            kind => {
                let content =
                    agent_files::load(&self.store, self.session, kind).unwrap_or_default();
                self.agent_file_editor = text_editor::Content::with_text(&content);
            }
        }
    }

    fn reload_checkpoints(&mut self) {
        self.checkpoints =
            match qyroq_core::checkpoints::list(&self.store, &self.workspace, self.session) {
                Ok(items) => items,
                Err(error) => {
                    self.checkpoint_status = error.to_string();
                    Vec::new()
                }
            };
    }

    pub(super) fn close(&mut self) -> Task<Message> {
        if self.syncing {
            self.closing = true;
            return Task::none();
        }
        if self.automation.pending() {
            self.closing = true;
            if let Some(cancel) = &self.automation.cancel {
                let _ = cancel.send(true);
            }
            return Task::none();
        }
        if self.restoring_checkpoint {
            self.closing = true;
            return Task::none();
        }
        if !self.tasks.is_empty() {
            self.closing = true;
            for task in self.tasks.values_mut() {
                let _ = task.cancel.send(true);
                task.permission = None;
                task.progress = "Stopping before closing…".into();
            }
            Task::none()
        } else {
            iced::exit()
        }
    }
}

/// Connect to Cloud Hybrid and prepare the remote execution target.
async fn codespace_setup(repo: String, token: String) -> Result<HybridState, String> {
    use qyroq_core::hybrid;
    let supplied = !token.trim().is_empty();
    let token = if token.trim().is_empty() {
        hybrid::load_github_token().await.ok()
    } else {
        Some(token)
    };
    let account = hybrid::gh_login(&token).await.map_err(|_| {
        "Sign in to GitHub with `gh auth login` in the terminal or enter a personal access token in the Codespaces form."
            .to_string()
    })?;
    hybrid::repo_check(&repo, &token).await.map_err(|_| {
        format!("Repository {repo} is missing or inaccessible. Create a private repository on GitHub or check your access.")
    })?;
    hybrid::ensure_ssh_key().map_err(|e| e.to_string())?;
    let codespace = hybrid::codespace_find(&repo, &token)
        .await
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    if supplied && let Some(secret) = &token {
        hybrid::store_github_token(secret)
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(HybridState::OnCodespaces {
        account,
        repo,
        codespace,
    })
}

async fn hybrid_setup(
    client_id: String,
    client_secret: Option<String>,
) -> Result<HybridState, String> {
    use qyroq_core::hybrid;
    let run = async {
        let secret = match client_secret {
            Some(secret) => {
                hybrid::store_oauth_client_secret(&secret).await?;
                secret
            }
            None => hybrid::load_oauth_client_secret().await?,
        };
        let client = hybrid::OAuthClient {
            client_id,
            client_secret: secret,
        };
        let access = match hybrid::load_refresh_token().await {
            Ok(refresh) => hybrid::refresh_access_token(&client, &refresh).await,
            Err(_) => Err("No refresh token saved".into()),
        };
        let access = match access {
            Ok(token) => token,
            Err(_) => {
                let (token, refresh) = hybrid::login_flow(&client).await?;
                hybrid::store_refresh_token(&refresh).await?;
                token
            }
        };
        let account = hybrid::fetch_account_email(&access)
            .await
            .unwrap_or_else(|_| "Google".into());
        let key_path = hybrid::ensure_ssh_key()?;
        let public = hybrid::public_key()?;
        let env = hybrid::start_environment(&access, &public).await?;
        let host = env
            .ssh_host
            .ok_or("Cloud Shell did not return an SSH host")?;
        let port = env
            .ssh_port
            .ok_or("Cloud Shell did not return an SSH port")? as u16;
        let user = env
            .ssh_username
            .ok_or("Cloud Shell did not return an SSH username")?;
        Ok(HybridState::On {
            account,
            project: "default".into(),
            ssh_host: host,
            ssh_port: port,
            ssh_user: user,
            key_path,
        })
    };
    run.await.map_err(|e: qyroq_core::Error| e.to_string())
}

pub(super) async fn read_clipboard() -> Option<String> {
    tokio::task::spawn_blocking(|| {
        arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.get_text())
            .ok()
    })
    .await
    .ok()
    .flatten()
}
