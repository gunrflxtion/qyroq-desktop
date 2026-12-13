use super::*;
use qyroq_core::{
    agent::{self, Event, Options},
    provider,
};

impl App {
    pub(super) fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Route(route) => {
                self.route = route;
                self.agent_menu = None;
                self.bubble_menu = None;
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
            Message::NewAgent if !self.busy => match self.store.create_session() {
                Ok(id) => {
                    self.agent_menu = None;
                    self.bubble_menu = None;
                    let _ = self.store.set_session_profile(id, self.profile_id);
                    self.session = id;
                    self.goal.clear();
                    self.actions.clear();
                    self.live.clear();
                    self.renaming = None;
                    if let Err(e) = self.reload() {
                        self.status = e.to_string();
                    }
                    self.agents = self.store.sessions().unwrap_or_default();
                }
                Err(e) => self.status = e.to_string(),
            },
            Message::AgentHover(hover) => self.hovered_agent = hover,
            Message::DeleteAgent(id) if !self.busy => {
                self.agent_menu = None;
                self.hovered_agent = None;
                if self.renaming == Some(id) {
                    self.renaming = None;
                }
                match self.store.delete_session(id) {
                    Ok(()) => {
                        self.agents.retain(|a| a.id != id);
                        if self.session == id {
                            self.session = match self.agents.first() {
                                Some(agent) => agent.id,
                                None => match self.store.create_session() {
                                    Ok(new) => {
                                        self.agents =
                                            self.store.sessions().unwrap_or_default();
                                        new
                                    }
                                    Err(e) => {
                                        self.status = e.to_string();
                                        return Task::none();
                                    }
                                },
                            };
                            self.goal.clear();
                            self.actions.clear();
                            self.live.clear();
                            if let Err(e) = self.reload() {
                                self.status = e.to_string();
                            }
                            if let Some(profile_id) = self
                                .agents
                                .iter()
                                .find(|a| a.id == self.session)
                                .and_then(|a| a.profile_id)
                                && let Some(profile) = self
                                    .profiles
                                    .iter()
                                    .find(|p| p.id == profile_id)
                                    .cloned()
                            {
                                self.select_profile(&profile);
                            }
                            let _ = self.refresh_choices();
                        }
                        self.status = "Agent dihapus".into();
                    }
                    Err(e) => self.status = e.to_string(),
                }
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
            Message::SelectAgent(id) if !self.busy => {
                self.agent_menu = None;
                self.bubble_menu = None;
                let now = std::time::Instant::now();
                let count = match self.agent_click_at {
                    Some((prev, at))
                        if prev == id
                            && now.duration_since(at)
                                < std::time::Duration::from_millis(600) =>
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
                    self.session = id;
                    self.route = Route::Chat;
                    self.renaming = None;
                    self.goal.clear();
                    self.actions.clear();
                    self.live.clear();
                    if let Err(e) = self.reload() {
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
                                if let Some(agent) =
                                    self.agents.iter_mut().find(|a| a.id == id)
                                {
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
            Message::TextMenu(target, open) => {
                self.editor_menu = matches!(target, TextTarget::Composer) && open;
                self.terminal_menu = matches!(target, TextTarget::Terminal) && open;
                self.agent_menu = None;
                self.bubble_menu = None;
            }
            Message::TextCopy(target) => {
                self.editor_menu = false;
                self.terminal_menu = false;
                if let Some(selected) = self.text_content(target).selection() {
                    return iced::clipboard::write(selected);
                }
            }
            Message::TextCut(target) => {
                self.editor_menu = false;
                self.terminal_menu = false;
                if self.text_edit_allowed(target) {
                    let selected = self.text_content_mut(target).selection();
                    if let Some(selected) = selected {
                        self.text_content_mut(target).perform(
                            text_editor::Action::Edit(text_editor::Edit::Delete),
                        );
                        return iced::clipboard::write(selected);
                    }
                }
            }
            Message::TextPaste(target) => {
                self.editor_menu = false;
                self.terminal_menu = false;
                // NOTE: iced::clipboard::read() never resolves in this VM
                // (the oneshot Task produces no message), so read the
                // clipboard directly with arboard on a blocking thread.
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(|| {
                            arboard::Clipboard::new()
                                .and_then(|mut clipboard| clipboard.get_text())
                                .ok()
                        })
                        .await
                        .ok()
                        .flatten()
                    },
                    move |text| Message::TextPasted(target, text),
                );
            }
            Message::TextPasted(target, Some(text)) if !text.is_empty() => {
                if self.text_edit_allowed(target) {
                    self.text_content_mut(target).perform(
                        text_editor::Action::Edit(text_editor::Edit::Paste(
                            std::sync::Arc::new(text),
                        )),
                    );
                }
            }
            Message::TextPasted(..) => {}
            Message::TextSelectAll(target) => {
                self.editor_menu = false;
                self.terminal_menu = false;
                self.text_content_mut(target)
                    .perform(text_editor::Action::SelectAll);
            }
            Message::Copy(text) => {
                self.bubble_menu = None;
                return iced::clipboard::write(text);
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
                    bubble.editor.perform(action);
                }
            }
            Message::Send => {
                self.editor_menu = false;
                return self.send();
            }
            Message::Stop => {
                if let Some(cancel) = &self.cancel {
                    let _ = cancel.send(true);
                }
                self.permission = None;
                self.status = "Stopping…".into();
            }
            Message::Tick => return self.poll(),
            Message::Service(service) if !self.saving => {
                self.service = service;
                self.connected = false;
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
            Message::ChooseModel(choice) if !self.busy => {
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
            Message::Access(mode) if !self.busy => {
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
                    if let HybridState::OnCodespaces { codespace, .. } = &self.hybrid {
                        let name = codespace.clone();
                        self.hybrid = HybridState::Off;
                        self.persist_hybrid();
                        self.status = "Cloud Hybrid dimatikan · codespace dimatikan".into();
                        return Task::perform(
                            codespace_stop_task(name),
                            Message::CodespaceStopped,
                        );
                    }
                    if self.hybrid.enabled() {
                        self.hybrid = HybridState::Off;
                        self.persist_hybrid();
                        self.status = "Cloud Hybrid dimatikan".into();
                    }
                    return Task::none();
                }
                if self.hybrid_cloud == "codespaces" {
                    if self.hybrid_repo.trim().is_empty() {
                        self.hybrid_popup = true;
                        return Task::none();
                    }
                    return self
                        .start_codespace_setup(self.hybrid_repo.trim().to_owned());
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
                let _ = self
                    .store
                    .set_setting("hybrid:cloud", &self.hybrid_cloud);
            }
            Message::HybridRepo(repo) => self.hybrid_repo = repo,
            Message::HybridGithubToken(token) => self.hybrid_github_token = token,
            Message::CodespaceStopped(Err(error)) => {
                self.status = format!("Codespace tidak berhasil dimatikan: {error}");
            }
            Message::HybridClientId(value) => self.hybrid_client_id = value,
            Message::HybridClientSecret(value) => self.hybrid_client_secret = value,
            Message::HybridConnect => {
                if self.hybrid_cloud == "codespaces" {
                    let repo = self.hybrid_repo.trim().to_owned();
                    if repo.is_empty() {
                        self.status =
                            "Isi repo GitHub dulu (mis. gunrflxtion/qyroq-desktop)".into();
                        return Task::none();
                    }
                    return self.start_codespace_setup(repo);
                }
                let client_id = self.hybrid_client_id.trim().to_owned();
                let client_secret = self.hybrid_client_secret.trim().to_owned();
                if client_id.is_empty() || client_secret.is_empty() {
                    self.status = "Isi OAuth client ID dan secret dulu".into();
                    return Task::none();
                }
                return self.start_hybrid_setup(client_id, Some(client_secret));
            }
            Message::HybridSetup(result) => {
                match result {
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
                            "Cloud Hybrid aktif".into()
                        } else {
                            format!("Cloud Hybrid aktif · {account}")
                        };
                    }
                    Err(error) => {
                        self.hybrid = HybridState::Failed(error.clone());
                        self.hybrid_popup = true;
                        self.persist_hybrid();
                        self.status = error;
                    }
                }
            }
            Message::Permission(approved) => {
                if let Some((_, response)) = self.permission.take() {
                    let _ = response.send(approved);
                }
            }
            Message::EditProvider(id) if !self.saving && !self.busy => {
                if let Some(profile) = self.profiles.iter().find(|p| p.id == id).cloned() {
                    self.select_profile(&profile);
                    self.provider_dialog = true;
                }
            }
            Message::DeleteProvider(id) if !self.saving && !self.busy => {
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
                    self.connected = false;
                    self.request_id += 1;
                    self.testing = false;
                }
            }
            Message::Level(level) if !self.busy => {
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
                    self.connected = false;
                    self.request_id += 1;
                    self.testing = false;
                }
            }
            Message::Key(key) if !self.saving => {
                self.key = key;
                self.connected = false;
                self.request_id += 1;
                self.testing = false;
            }
            Message::Peek => self.peek = !self.peek,
            Message::Test if !self.testing && !self.saving => {
                self.testing = true;
                self.connected = false;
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
                        self.connected = true;
                        self.status = format!("Connected · {} models available", models.len());
                        self.model_names = models;
                        if !self.model.is_empty() && !self.model_names.contains(&self.model) {
                            self.model_names.push(self.model.clone());
                        }
                        self.models = combo_box::State::new(self.model_names.clone());
                    }
                    Err(error) => {
                        self.connected = false;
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
            Message::Theme(mode) => {
                self.theme_mode = mode;
                if let Err(e) = self
                    .store
                    .set_setting("theme", &serde_json::to_string(&mode).unwrap_or_default())
                {
                    self.status = e.to_string();
                }
            }
            Message::OsTheme(dark) => self.system_dark = dark,
            Message::PickProject if !self.busy => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title("Select project folder")
                            .pick_folder()
                            .await
                            .map(|f| f.path().to_owned())
                    },
                    Message::PickedProject,
                );
            }
            Message::PickedProject(Some(path)) if !self.busy => match path.canonicalize() {
                Ok(path) if path.is_dir() => {
                    if let Err(e) = self.store.set_setting("workspace", &path.to_string_lossy()) {
                        self.status = e.to_string();
                    } else {
                        self.workspace = path;
                    }
                }
                _ => self.status = "Select an existing project directory".into(),
            },
            Message::Attach if !self.busy => {
                return Task::perform(
                    async {
                        Ok(rfd::AsyncFileDialog::new()
                            .set_title("Attach context files")
                            .pick_files()
                            .await
                            .unwrap_or_default()
                            .into_iter()
                            .map(|f| f.path().to_owned())
                            .collect())
                    },
                    Message::Attached,
                );
            }
            Message::Attached(result) => match result {
                Ok(paths) => {
                    for path in paths {
                        if self.attachments.len() < 8 && !self.attachments.contains(&path) {
                            self.attachments.push(path);
                        }
                    }
                }
                Err(e) => self.status = e,
            },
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
                    return window::run(id, crate::vibrancy::apply).map(Message::Backdrop);
                }
            }
            Message::WindowEvent((id, event)) => {
                self.window = Some(id);
                match event {
                    window::Event::Resized(size) => self.width = size.width,
                    window::Event::CloseRequested => return self.close(),
                    _ => {}
                }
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
                    let _ = std::process::Command::new("xdg-open").arg(uri).spawn();
                }
            }
            Message::Diff => {
                let workspace = self.workspace.clone();
                return Task::perform(
                    async move {
                        let mut command = tokio::process::Command::new("git");
                        command
                            .args(["diff", "--no-ext-diff", "--no-textconv"])
                            .current_dir(workspace);
                        qyroq_core::sandbox::output(command, 10)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::DiffResult,
                );
            }
            Message::DiffResult(result) => {
                self.document_title = "Review".into();
                self.diff = Some(result.unwrap_or_else(|e| e));
            }
            Message::Terminal => self.terminal = true,
            Message::TerminalEdit(action) => {
                if matches!(action, text_editor::Action::Click(_)) {
                    self.terminal_menu = false;
                }
                let editing = action.is_edit();
                if editing && (self.terminal_busy || !self.terminal_in_input_zone()) {
                    // History is read-only, and no typing while a command runs.
                } else {
                    self.terminal_editor.perform(action);
                }
            }
            Message::RunCommand if !self.terminal_busy => {
                let command = self.terminal_command();
                if command.is_empty() {
                    self.terminal_append("\n$ ");
                } else {
                    self.terminal_busy = true;
                    self.terminal_append("\n");
                    return Task::perform(
                        tools::command(self.workspace.clone(), command),
                        Message::CommandResult,
                    );
                }
            }
            Message::CommandResult(result) => {
                self.terminal_busy = false;
                self.terminal_append(&result.unwrap_or_else(|e| e));
                self.terminal_append("\n$ ");
                self.terminal_trim_history();
            }
            Message::OpenFile => {
                return Task::perform(
                    tools::open_file(self.workspace.clone()),
                    Message::OpenedFile,
                );
            }
            Message::OpenedFile(Ok(Some((path, content)))) => {
                self.document_title = path.to_string_lossy().into_owned();
                self.diff = Some(content);
            }
            Message::OpenedFile(Err(error)) => {
                self.document_title = "Open File".into();
                self.diff = Some(error);
            }
            Message::Dismiss => {
                self.diff = None;
                self.terminal = false;
                self.provider_dialog = false;
                self.agent_menu = None;
                self.bubble_menu = None;
                self.editor_menu = false;
                self.terminal_menu = false;
            }
            Message::Tests if !self.busy => {
                self.editor = text_editor::Content::with_text(
                    "Run the project's integration tests. Inspect the project first, use its existing test commands, and report the actual result. Do not install dependencies or change files unless required by the test itself.",
                );
                return self.send();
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
        self.status = "Menyiapkan Codespaces…".into();
        Task::perform(codespace_setup(repo, token), Message::HybridSetup)
    }
    fn start_hybrid_setup(
        &mut self,
        client_id: String,
        client_secret: Option<String>,
    ) -> Task<Message> {
        let _ = self
            .store
            .set_setting("hybrid:client_id", client_id.trim());
        self.hybrid = HybridState::Preparing;
        self.hybrid_popup = false;
        self.persist_hybrid();
        self.status = "Menyiapkan Cloud Hybrid…".into();
        Task::perform(
            hybrid_setup(client_id, client_secret),
            Message::HybridSetup,
        )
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
    fn send(&mut self) -> Task<Message> {
        if self.busy || self.closing {
            return Task::none();
        }
        let prompt = self.editor.text().trim().to_owned();
        if prompt.is_empty() {
            return Task::none();
        }
        // Cloud Hybrid: klasifikasikan tugas sebelum dikirim, supaya router
        // tahu tujuan eksekusinya (lokal atau cloud).
        let level = {
            let bytes: usize = self
                .attachments
                .iter()
                .filter_map(|p| std::fs::metadata(p).ok())
                .map(|m| m.len() as usize)
                .sum();
            qyroq_core::hybrid::classify(&prompt, self.attachments.len(), bytes)
        };
        let config = self.config();
        if let Err(e) = config.validate() {
            self.status = e.to_string();
            self.route = Route::Providers;
            return Task::none();
        }
        let setup = (|| -> qyroq_core::Result<(i64, Vec<ChatMessage>)> {
            let mut prompt = prompt.clone();
            for path in &self.attachments {
                use std::io::Read;
                let file = std::fs::File::open(path)?;
                if !file.metadata()?.is_file() {
                    return Err("Attachment must be a regular file".into());
                }
                let mut bytes = vec![];
                file.take(16385).read_to_end(&mut bytes)?;
                if bytes.len() > 16384 {
                    return Err("Each text attachment must be at most 16 KiB".into());
                }
                let content = String::from_utf8(bytes)
                    .map_err(|_| "Only UTF-8 text attachments are supported")?;
                prompt.push_str(&format!(
                    "\n\n<attached-file path={:?}>\n{}\n</attached-file>",
                    path, content
                ));
            }
            if prompt.len() > 32768 {
                return Err("Message and attachments exceed 32 KiB".into());
            }
            let mut context = self.store.messages(self.session)?;
            context.push(ChatMessage {
                role: "user".into(),
                content: prompt.clone(),
            });
            qyroq_core::engine::validate_context(&context)?;
            let run = self.store.begin_run(self.session, &prompt)?;
            Ok((run, context))
        })();
        let (run, messages) = match setup {
            Ok(value) => value,
            Err(e) => {
                self.status = e.to_string();
                return Task::none();
            }
        };
        self.goal = prompt;
        self.run = Some(run);
        self.busy = true;
        self.actions.clear();
        self.live.clear();
        self.live_markdown = markdown::Content::new();
        self.editor = text_editor::Content::new();
        self.attachments.clear();
        self.route = Route::Chat;
        self.model_popup = false;
        self.status = "Working…".into();
        if let Err(e) = self.reload() {
            self.status = e.to_string();
        }
        let (sender, receiver) = mpsc::channel();
        let (cancel, watch) = tokio::sync::watch::channel(false);
        self.events = Some(receiver);
        self.cancel = Some(cancel);
        let database = self.database.clone();
        let mut options = Options {
            workspace: self.workspace.clone(),
            full_access: true,
            access_mode: self.access_mode,
            effort: Some(match self.level {
                Level::Low => provider::Effort::Low,
                Level::High => provider::Effort::High,
                Level::Max => provider::Effort::Max,
            }),
            max_steps: match self.level {
                Level::Low => 4,
                Level::High => 12,
                Level::Max => 32,
            },
            max_tokens: match self.level {
                Level::Low => 32768,
                Level::High => 131072,
                Level::Max => 524288,
            },
            timeout_secs: match self.level {
                Level::Low => 120,
                Level::High => 600,
                Level::Max => 1800,
            },
            ..Default::default()
        };
        // Cloud Hybrid: tugas medium/high yang hybrid-nya aktif dirutekan
        // ke cloud; low dan hybrid yang mati tetap lokal (route() sudah
        // mengembalikan Local untuk keduanya).
        let destination = qyroq_core::hybrid::route(level, &self.hybrid);
        if destination != qyroq_core::hybrid::Destination::Local
            && let Some(mut target) = self.hybrid.target()
        {
            target.destination = destination;
            options.hybrid = Some(target);
            self.status = format!("Routing ke cloud ({level})…");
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
                            error.to_string().contains("dibatalkan")
                                || error.to_string().contains("cancelled"),
                            &error.to_string(),
                        )
                        .map_err(|e| e.to_string()),
                },
                Err(e) => Err(e.to_string()),
            }
            .map_or_else(|error| Err(error.into()), |_| result);
            let _ = sender.send(Event::Finished(result));
        });
        iced::widget::operation::snap_to_end("chat-feed")
    }
    fn poll(&mut self) -> Task<Message> {
        let events = self
            .events
            .as_ref()
            .map(|rx| {
                (0..1024)
                    .filter_map(|_| rx.try_recv().ok())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for event in events {
            match event {
                Event::Delta(delta) => {
                    self.live.push_str(&delta);
                    self.live_markdown.push_str(&delta);
                }
                Event::Progress(progress) => {
                    self.status = "Agent working…".into();
                    self.actions.push(progress);
                }
                Event::Permission {
                    tool,
                    arguments,
                    response,
                } => {
                    self.permission = Some((
                        format!(
                            "{tool}\n{}",
                            serde_json::to_string_pretty(&arguments).unwrap_or_default()
                        ),
                        response,
                    ));
                    self.status = "Waiting for your approval".into();
                }
                Event::Finished(result) => {
                    self.busy = false;
                    self.cancel = None;
                    self.permission = None;
                    self.events = None;
                    self.status = match result {
                        Ok(_) => {
                            self.connected = true;
                            "Completed".into()
                        }
                        Err(e) => {
                            self.connected = false;
                            e.to_string()
                        }
                    };
                    self.live.clear();
                    self.live_markdown = markdown::Content::new();
                    if let Err(e) = self.reload() {
                        self.status = e.to_string();
                    }
                    if let Some(run) = self.run {
                        self.actions = self
                            .store
                            .recent_actions(run, 16)
                            .unwrap_or_else(|_| self.actions.clone());
                    }
                    qyroq_core::release_idle_memory();
                    if self.closing {
                        return iced::exit();
                    }
                }
            }
        }
        iced::widget::operation::snap_to_end("chat-feed")
    }
    fn close(&mut self) -> Task<Message> {
        if self.busy {
            self.closing = true;
            if let Some(cancel) = &self.cancel {
                let _ = cancel.send(true);
            }
            self.status = "Stopping before closing…".into();
            Task::none()
        } else {
            iced::exit()
        }
    }
}

/// Setup Cloud Hybrid di background: login Google lewat pop-up (atau pakai
/// refresh token yang sudah tersimpan), daftarkan kunci SSH aplikasi ke
/// Cloud Shell lewat API, lalu ambil alamat SSH-nya.
async fn codespace_setup(repo: String, token: String) -> Result<HybridState, String> {
    use qyroq_core::hybrid;
    let token = if token.trim().is_empty() {
        hybrid::load_github_token().await.ok()
    } else {
        hybrid::store_github_token(&token)
            .await
            .map_err(|e| e.to_string())?;
        Some(token)
    };
    let account = hybrid::gh_login(&token).await.map_err(|_| {
        "Login GitHub dulu: jalankan `gh auth login` di terminal, atau tempel PAT di form Codespaces."
            .to_string()
    })?;
    hybrid::repo_check(&repo, &token).await.map_err(|_| {
        format!("Repo {repo} tidak ditemukan atau tidak bisa diakses. Buat dulu repo privatnya di GitHub.")
    })?;
    let codespace = match hybrid::codespace_find(&repo, &token)
        .await
        .map_err(|e| e.to_string())?
    {
        Some(name) => name,
        None => hybrid::codespace_create(&repo, &token)
            .await
            .map_err(|e| e.to_string())?,
    };
    hybrid::codespace_run(&codespace, "echo ok", &token)
        .await
        .map_err(|e| e.to_string())?;
    Ok(HybridState::OnCodespaces {
        account,
        repo,
        codespace,
    })
}

async fn codespace_stop_task(name: String) -> Result<(), String> {
    let token = qyroq_core::hybrid::load_github_token().await.ok();
    qyroq_core::hybrid::codespace_stop(&name, &token)
        .await
        .map_err(|e| e.to_string())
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
            Err(_) => Err("belum ada refresh token".into()),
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
        hybrid::start_environment(&access).await?;
        hybrid::add_public_key(&access, &public).await?;
        let env = hybrid::get_environment(&access).await?;
        let host = env
            .ssh_host
            .ok_or("Cloud Shell tidak mengembalikan alamat SSH")?;
        let port = env
            .ssh_port
            .ok_or("Cloud Shell tidak mengembalikan port SSH")? as u16;
        let user = env
            .ssh_username
            .ok_or("Cloud Shell tidak mengembalikan username SSH")?;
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

impl App {
    const TERMINAL_PROMPT: &str = "$ ";

    fn text_content(&self, target: TextTarget) -> &text_editor::Content {
        match target {
            TextTarget::Composer => &self.editor,
            TextTarget::Terminal => &self.terminal_editor,
        }
    }

    fn text_content_mut(&mut self, target: TextTarget) -> &mut text_editor::Content {
        match target {
            TextTarget::Composer => &mut self.editor,
            TextTarget::Terminal => &mut self.terminal_editor,
        }
    }

    fn text_edit_allowed(&self, target: TextTarget) -> bool {
        match target {
            TextTarget::Composer => true,
            TextTarget::Terminal => !self.terminal_busy && self.terminal_in_input_zone(),
        }
    }

    fn terminal_last_line(&self) -> String {
        self.terminal_editor
            .line(self.terminal_editor.line_count().saturating_sub(1))
            .map(|line| line.text.into_owned())
            .unwrap_or_default()
    }

    fn terminal_command(&self) -> String {
        self.terminal_last_line()
            .strip_prefix(Self::TERMINAL_PROMPT)
            .unwrap_or("")
            .trim()
            .to_owned()
    }

    fn terminal_in_input_zone(&self) -> bool {
        let cursor = self.terminal_editor.cursor();
        cursor.position.line == self.terminal_editor.line_count().saturating_sub(1)
            && cursor.position.column >= Self::TERMINAL_PROMPT.len()
            && self.terminal_last_line().starts_with(Self::TERMINAL_PROMPT)
    }

    fn terminal_append(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.terminal_editor
            .perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
        self.terminal_editor.perform(text_editor::Action::Edit(
            text_editor::Edit::Paste(std::sync::Arc::new(text.to_owned())),
        ));
    }

    fn terminal_trim_history(&mut self) {
        let text = self.terminal_editor.text();
        if text.len() <= 131072 {
            return;
        }
        let cut = text.len() - 131072;
        let mut start = text[cut..]
            .find('\n')
            .map(|index| cut + index + 1)
            .unwrap_or(cut);
        while !text.is_char_boundary(start) {
            start += 1;
        }
        self.terminal_editor = text_editor::Content::with_text(&text[start..]);
        self.terminal_editor
            .perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
    }
}
