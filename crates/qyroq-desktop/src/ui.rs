mod automation;
mod browser;
mod cloud;
mod dialogs;
mod extensions;
mod profiles;
mod servers;
mod terminal;
mod tools;
mod update;
mod view;

use crate::{
    layout,
    theme::{ThemeMode, ThemeTokens},
};
use iced::{
    Subscription, Task, Theme,
    widget::{combo_box, markdown, text_editor},
    window,
};
use qyroq_core::agent::AccessMode;
use qyroq_core::hybrid::HybridState;
use qyroq_core::{
    Message as ChatMessage,
    provider::{Config, Provider},
    store::{self, Session, Store},
};

use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Chat,
    General,
    Appearance,
    Providers,
    Mcp,
    Lsp,
    Automation,
    Plugins,
    CloudSync,
    Browser,
    Advanced,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Service {
    OpenAi,
    Anthropic,
    Gemini,
    Custom,
    Ollama,
    Subq,
}
impl Service {
    const ALL: [Self; 6] = [
        Self::OpenAi,
        Self::Anthropic,
        Self::Gemini,
        Self::Custom,
        Self::Ollama,
        Self::Subq,
    ];
    fn provider(self) -> Provider {
        match self {
            Self::OpenAi | Self::Custom | Self::Subq => Provider::OpenAi,
            Self::Anthropic => Provider::Anthropic,
            Self::Gemini => Provider::Gemini,
            Self::Ollama => Provider::Ollama,
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
            Self::Custom => "custom",
            Self::Ollama => "ollama",
            Self::Subq => "subq",
        }
    }
    fn endpoint(self) -> &'static str {
        match self {
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com/v1",
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            Self::Custom => "",
            Self::Ollama => "http://127.0.0.1:11434",
            Self::Subq => "https://api.subq.ai/v1",
        }
    }
    fn legacy(self) -> usize {
        match self {
            Self::OpenAi | Self::Custom => 2,
            Self::Anthropic => 3,
            Self::Gemini => 4,
            Self::Ollama => 1,
            Self::Subq => 5,
        }
    }
}
impl std::fmt::Display for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::OpenAi => "OpenAI",
            Self::Anthropic => "Anthropic",
            Self::Gemini => "Gemini",
            Self::Custom => "OpenAI-compatible",
            Self::Ollama => "Ollama",
            Self::Subq => "SubQ",
        })
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Level {
    Low,
    High,
    Max,
}
impl std::fmt::Display for Level {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
#[derive(Debug, Clone)]
pub struct ModelChoice {
    profile: u64,
    model: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextTarget {
    Composer,
    Terminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderField {
    Service,
    Key,
    Endpoint,
    Model,
}

#[derive(Debug, Clone)]
pub enum Message {
    Route(Route),
    ChatScrolled(i64, f32),
    ScrollToLatest,
    Browser(browser::Action),
    Left,
    Right,
    NewAgent,
    SelectAgent(i64),
    AgentHover(Option<i64>),
    DeleteAgent(i64),
    RenameAgent(i64),
    AgentMenu(Option<i64>),
    BubbleMenu(Option<usize>),
    ContextAt(Box<Message>, iced::Point),
    FieldMenu(Option<ProviderField>),
    FieldCopy(ProviderField),
    FieldPaste(ProviderField),
    FieldPasted(ProviderField, u64, Option<String>),
    RenameText(String),
    RenameCommit,
    RenameCancel,
    Editor(text_editor::Action),
    TextMenu(TextTarget, bool),
    TextCut(TextTarget),
    TextCopy(TextTarget),
    TextPaste(TextTarget),
    TextSelectAll(TextTarget),
    TextPasted(TextTarget, Option<String>),
    Send,
    CopyBubble(usize),
    CopyBubbleSelection(usize),
    BubbleEdit(usize, text_editor::Action),
    Stop,
    Tick,
    Service(Service),
    Model(String),
    ModelMenu(bool),
    AccessMenu(bool),
    Access(AccessMode),
    HybridSwitch(bool),
    HybridMenu(bool),
    HybridCloud(String),
    HybridRepo(String),
    HybridGithubToken(String),
    HybridClientId(String),
    HybridClientSecret(String),
    HybridConnect,
    HybridSetup(Result<HybridState, String>),
    Permission(i64, qyroq_core::agent::Approval),
    ResetApprovals,
    RedTeam(bool),
    EditProvider(u64),
    DeleteProvider(u64),
    RemoveEndpoint(usize),
    EndpointAt(usize, String),
    Terminal,
    TerminalWake,
    TerminalPaste(u64, Option<String>),
    OpenFile,
    OpenedFile(u64, Result<Option<(PathBuf, String)>, String>),
    ChooseModel(ModelChoice),
    Level(Level),
    Key(String),
    Peek,
    Save,
    SaveNew,
    Test,
    Models(u64, Result<Vec<String>, String>),
    Saved(Result<(), String>),
    Theme(ThemeMode),
    Transparency(u8),
    Server(servers::Server, servers::Action),
    Automation(automation::Action),
    Plugin(extensions::Action),
    Cloud(cloud::Action),
    OsTheme(bool),
    PickProject,
    PickedProject(Option<PathBuf>),
    Attach,
    Attached(Result<Vec<PathBuf>, String>),
    RemoveAttachment(usize),
    Reasoning(usize),
    Window(Option<window::Id>),
    WindowEvent((window::Id, window::Event)),
    Frame,
    Backdrop(String),
    Drag,
    Minimize,
    Resize(window::Direction),
    Maximize,
    Close,
    Link(String),
    Diff,
    GitReview(tools::GitView),
    DiffResult(u64, Result<String, String>),
    Checkpoints,
    SelectCheckpoint(Option<i64>),
    RestoreCheckpoint(i64),
    CheckpointRestored(Result<String, String>),
    Dismiss,
    Tests,
}
enum WorkspacePanel {
    Chat,
    Review {
        request: u64,
        text: String,
        view: tools::GitView,
    },
    Checkpoints,
    Terminal,
    File {
        title: String,
        text: String,
    },
}

struct Bubble {
    role: String,
    editor: text_editor::Content,
    raw: String,
    reasoning: String,
    expanded: bool,
    formatted: Option<markdown::Content>,
    selecting: bool,
}
impl Bubble {
    fn new(message: ChatMessage) -> Self {
        let (reasoning, content) = split_reasoning(&message.content);
        Self {
            formatted: (message.role == "assistant").then(|| markdown::Content::parse(content)),
            selecting: false,
            role: message.role,
            editor: text_editor::Content::with_text(content),
            raw: content.to_owned(),
            reasoning: reasoning.into(),
            expanded: false,
        }
    }
}
fn split_reasoning(text: &str) -> (&str, &str) {
    if let Some(tail) = text.strip_prefix("<think>")
        && let Some((thought, body)) = tail.split_once("</think>")
    {
        return (thought.trim(), body.trim());
    }
    ("", text)
}
pub struct App {
    store: Store,
    database: PathBuf,
    session: i64,
    agents: Vec<Session>,
    renaming: Option<i64>,
    rename_text: String,
    hovered_agent: Option<i64>,
    agent_menu: Option<i64>,
    bubble_menu: Option<usize>,
    context_point: iced::Point,
    field_menu: Option<ProviderField>,
    field_paste_id: u64,
    agent_click_at: Option<(i64, std::time::Instant)>,
    agent_click_count: u8,
    bubbles: Vec<Bubble>,
    chat_scroll: f32,
    editor: text_editor::Content,
    editor_menu: bool,
    route: Route,
    browser_session: qyroq_core::integrations::BrowserSession,
    browser_port: String,
    browser_status: String,
    left: bool,
    right: bool,
    width: f32,
    theme_mode: ThemeMode,
    mcp: servers::Settings,
    lsp: servers::Settings,
    automation: automation::Settings,
    plugin_editor: text_editor::Content,
    plugin_status: String,
    sync_repo: String,
    sync_token: String,
    syncing: bool,
    sync_status: String,
    window_transparency: Option<u8>,
    system_dark: bool,
    service: Service,
    model: String,
    endpoint: String,
    endpoints: Vec<String>,
    key: String,
    peek: bool,
    models: combo_box::State<String>,
    model_names: Vec<String>,
    model_choices: Vec<ModelChoice>,
    model_popup: bool,
    access_popup: bool,
    access_mode: AccessMode,
    hybrid: HybridState,
    hybrid_popup: bool,
    hybrid_cloud: String,
    hybrid_repo: String,
    hybrid_github_token: String,
    hybrid_client_id: String,
    hybrid_client_secret: String,
    permission: Option<PendingApproval>,
    profiles: Vec<profiles::ProviderProfile>,
    profile_id: Option<u64>,
    provider_dialog: bool,
    workspace_panel: WorkspacePanel,
    checkpoints: Vec<qyroq_core::checkpoints::Checkpoint>,
    selected_checkpoint: Option<i64>,
    restoring_checkpoint: bool,
    checkpoint_status: String,
    panel_request: u64,
    terminal: Option<terminal::Session>,
    terminal_error: String,
    terminal_menu: bool,
    level: Level,
    workspace: PathBuf,
    attachments: Vec<PathBuf>,
    busy: bool,
    saving: bool,
    testing: bool,
    request_id: u64,
    connected: Option<bool>,
    general_status: String,
    red_team: qyroq_core::red_team::RedTeam,
    audit_left: i64,
    status: String,
    goal: String,
    workspace_edited: bool,
    live_markdown: markdown::Content,
    events: Option<mpsc::Receiver<qyroq_core::agent::Event>>,
    cancel: Option<tokio::sync::watch::Sender<bool>>,
    run: Option<i64>,
    closing: bool,
    window: Option<window::Id>,
    started: Instant,
    painted: bool,
    backdrop: String,
}

struct PendingApproval {
    id: i64,
    title: String,
    scope: Option<String>,
    details: String,
    rememberable: bool,
    response: tokio::sync::oneshot::Sender<qyroq_core::agent::Approval>,
}
impl App {
    fn new(store: Store, database: PathBuf, started: Instant) -> qyroq_core::Result<Self> {
        store.recover()?;
        let sessions = store.sessions()?;
        let last = store.setting("current_session", "")?.parse::<i64>().ok();
        let session = match last
            .filter(|id| sessions.iter().any(|s| s.id == *id))
            .or_else(|| sessions.first().map(|s| s.id))
        {
            Some(id) => id,
            None => store.create_session()?,
        };
        let service = match store.setting("native:service", "")?.as_str() {
            "anthropic" => Service::Anthropic,
            "gemini" => Service::Gemini,
            "custom" => Service::Custom,
            "ollama" => Service::Ollama,
            "openai" => Service::OpenAi,
            "subq" => Service::Subq,
            _ => match store.setting("provider", "2")?.as_str() {
                "1" => Service::Ollama,
                "3" => Service::Anthropic,
                "4" => Service::Gemini,
                _ => Service::OpenAi,
            },
        };
        let model = store.setting(
            &format!("native:{}:model", service.key()),
            &store.setting(&format!("provider:{}:model", service.legacy()), "")?,
        )?;
        let endpoint = store.setting(
            &format!("native:{}:endpoint", service.key()),
            &store.setting(
                &format!("provider:{}:endpoint", service.legacy()),
                service.endpoint(),
            )?,
        )?;
        let workspace =
            PathBuf::from(store.setting("workspace", &std::env::current_dir()?.to_string_lossy())?);
        let theme_mode =
            serde_json::from_str(&store.setting("theme", "\"System\"")?).unwrap_or_default();
        let bubbles = store
            .messages(session)?
            .into_iter()
            .map(Bubble::new)
            .collect();
        let left = store.setting("ui:left", "open")? == "open";
        let right = store.setting("ui:right", "open")? == "open";
        let level = serde_json::from_str(&store.setting("native:level", r#""High""#)?)
            .unwrap_or(Level::High);
        let mut model_names: Vec<String> = serde_json::from_str(
            &store.setting(&format!("native:{}:models", service.key()), "[]")?,
        )
        .unwrap_or_default();
        if !model.is_empty() && !model_names.contains(&model) {
            model_names.push(model.clone());
        }
        let store_access = store.setting("native:access", "\"Full\"")?;
        let hybrid: HybridState = serde_json::from_str(&store.setting("hybrid:state", "\"Off\"")?)
            .unwrap_or(HybridState::Off);
        let hybrid_cloud = store
            .setting("hybrid:cloud", "shell")
            .unwrap_or_else(|_| "shell".into());
        let hybrid_repo = store
            .setting("hybrid:repo", qyroq_core::hybrid::CODESPACES_DEFAULT_REPO)
            .unwrap_or_else(|_| qyroq_core::hybrid::CODESPACES_DEFAULT_REPO.into());
        let window_transparency = store
            .setting("ui:window_transparency", "")?
            .parse::<u8>()
            .ok()
            .filter(|&value| value <= 100);
        let server_settings = |server: servers::Server| -> qyroq_core::Result<_> {
            Ok(servers::Settings::from_saved(
                serde_json::from_str(&store.setting(server.key(), "{}")?).unwrap_or_default(),
            ))
        };
        let mcp = server_settings(servers::Server::Mcp)?;
        let lsp = server_settings(servers::Server::Lsp)?;
        let plugin_editor = text_editor::Content::with_text(&store.setting("plugins:local", "[]")?);
        let sync_repo = store.setting("sync:repo", "")?;
        let browser_session = match store.setting("browser:session", "")?.as_str() {
            "temporary" => qyroq_core::integrations::BrowserSession::Temporary,
            "chrome" => qyroq_core::integrations::BrowserSession::Chrome,
            value => value
                .parse::<u16>()
                .ok()
                .filter(|port| *port >= 1024)
                .map(qyroq_core::integrations::BrowserSession::Firefox)
                .unwrap_or_else(qyroq_core::integrations::BrowserSession::preferred),
        };
        let red_team = qyroq_core::red_team::RedTeam::load(&store)?;
        let audit_left = red_team.seconds_left();
        let mut app = Self {
            red_team,
            audit_left,
            browser_session,
            store,
            database,
            session,
            agents: sessions,
            renaming: None,
            rename_text: String::new(),
            hovered_agent: None,
            agent_menu: None,
            bubble_menu: None,
            context_point: iced::Point::ORIGIN,
            field_menu: None,
            field_paste_id: 0,
            agent_click_at: None,
            agent_click_count: 0,
            bubbles,
            chat_scroll: 0.,
            editor: text_editor::Content::new(),
            editor_menu: false,
            route: Route::Chat,
            browser_port: match browser_session {
                qyroq_core::integrations::BrowserSession::Firefox(port) => port.to_string(),
                _ => "9223".into(),
            },
            browser_status: String::new(),
            left,
            right,
            width: 1280.,
            theme_mode,
            mcp,
            lsp,
            automation: automation::Settings::default(),
            plugin_editor,
            plugin_status: String::new(),
            sync_repo,
            sync_token: String::new(),
            syncing: false,
            sync_status: String::new(),
            window_transparency,
            system_dark: true,
            service,
            model: model.clone(),
            endpoints: vec![endpoint.clone()],
            endpoint,
            key: String::new(),
            peek: false,
            models: combo_box::State::new(model_names.clone()),
            model_names,
            model_choices: vec![],
            model_popup: false,
            access_popup: false,
            access_mode: serde_json::from_str(&store_access).unwrap_or_default(),
            hybrid,
            hybrid_popup: false,
            hybrid_cloud,
            hybrid_repo,
            hybrid_github_token: String::new(),
            hybrid_client_id: String::new(),
            hybrid_client_secret: String::new(),
            permission: None,
            profiles: vec![],
            profile_id: None,
            provider_dialog: false,
            workspace_panel: WorkspacePanel::Chat,
            checkpoints: vec![],
            selected_checkpoint: None,
            restoring_checkpoint: false,
            checkpoint_status: String::new(),
            panel_request: 0,
            terminal: None,
            terminal_error: String::new(),
            terminal_menu: false,
            level,
            workspace: workspace.clone(),
            attachments: vec![],
            busy: false,
            saving: false,
            testing: false,
            request_id: 0,
            connected: None,
            general_status: String::new(),
            status: "Ready".into(),
            goal: String::new(),
            workspace_edited: false,
            live_markdown: markdown::Content::new(),
            events: None,
            cancel: None,
            run: None,
            closing: false,
            window: None,
            started,
            painted: false,
            backdrop: String::new(),
        };
        app.load_chat()?;
        app.load_profiles()?;
        if let Some(profile_id) = app
            .agents
            .iter()
            .find(|s| s.id == session)
            .and_then(|s| s.profile_id)
            && let Some(profile) = app.profiles.iter().find(|p| p.id == profile_id).cloned()
        {
            app.select_profile(&profile);
        }
        app.refresh_choices()?;
        Ok(app)
    }
    fn load_chat(&mut self) -> qyroq_core::Result<()> {
        self.chat_scroll = 0.;
        self.status = self.store.chat_status(self.session)?;
        self.reload()
    }

    fn reload(&mut self) -> qyroq_core::Result<()> {
        let messages = self.store.messages(self.session)?;
        self.goal = messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| m.content.chars().take(512).collect())
            .unwrap_or_default();
        self.bubbles = messages.into_iter().map(Bubble::new).collect();
        self.run = self.store.last_run(self.session)?;
        self.workspace_edited = self
            .run
            .map(|run| self.store.run_edited_workspace(run))
            .transpose()?
            .unwrap_or_default();
        self.store
            .set_setting("current_session", &self.session.to_string())?;
        Ok(())
    }
    fn refresh_choices(&mut self) -> qyroq_core::Result<()> {
        use std::collections::HashMap;
        let mut choices: Vec<ModelChoice> = vec![];
        let mut routes = HashMap::new();
        let mut profiles: Vec<_> = self.profiles.iter().collect();
        profiles.sort_by_key(|p| Service::ALL.iter().position(|s| *s == p.service));
        for profile in profiles {
            let endpoints: Vec<_> = profile
                .endpoints
                .iter()
                .map(|endpoint| endpoint.trim().trim_end_matches('/'))
                .collect();
            let models = routes
                .entry((profile.service.key(), endpoints))
                .or_insert_with(HashMap::<&str, usize>::new);
            for model in profile.models.iter().chain(std::iter::once(&profile.model)) {
                let model = model.trim();
                if model.is_empty() {
                    continue;
                }
                if let Some(&index) = models.get(model) {
                    if self.profile_id == Some(profile.id) {
                        choices[index].profile = profile.id;
                    }
                } else {
                    models.insert(model, choices.len());
                    choices.push(ModelChoice {
                        profile: profile.id,
                        model: model.to_owned(),
                    });
                }
            }
        }
        self.model_choices = choices;
        Ok(())
    }
    fn config(&self) -> Config {
        Config {
            provider: self.service.provider(),
            endpoint: self.endpoint.trim().into(),
            model: self.model.trim().into(),
            output_limit: match self.level {
                Level::Low => 2048,
                Level::High => 8192,
                Level::Max => 16384,
            },
        }
    }
    fn tokens(&self) -> ThemeTokens {
        let mut tokens = ThemeTokens::new(self.dark());
        if let Some(value) = self.window_transparency {
            tokens.base.a = f32::from(100 - value) / 100.;
        }
        tokens
    }
    fn transparency(&self) -> u8 {
        ((1. - self.tokens().base.a) * 100.).round() as u8
    }
    fn dark(&self) -> bool {
        match self.theme_mode {
            ThemeMode::System => self.system_dark,
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        }
    }
    fn theme(&self) -> Theme {
        let t = self.tokens();
        Theme::custom(
            "Qyroq",
            iced::theme::Palette {
                background: if self.dark() {
                    iced::Color::from_rgb8(18, 22, 28)
                } else {
                    iced::Color::from_rgb8(246, 248, 250)
                },
                text: t.text,
                primary: t.accent,
                success: iced::Color::from_rgb8(63, 185, 80),
                warning: iced::Color::from_rgb8(210, 153, 34),
                danger: iced::Color::from_rgb8(248, 81, 73),
            },
        )
    }
    fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![
            window::events().map(Message::WindowEvent),
            Subscription::run(theme_changes),
        ];
        if !self.painted {
            subscriptions.push(window::frames().map(|_| Message::Frame));
        }
        if self.busy {
            subscriptions.push(iced::time::every(Duration::from_millis(30)).map(|_| Message::Tick));
        }

        if !self.busy && self.route == Route::Advanced && self.audit_left > 0 {
            subscriptions.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick));
        }
        if let Some(terminal) = &self.terminal
            && matches!(self.workspace_panel, WorkspacePanel::Terminal)
        {
            subscriptions.push(terminal.subscription());
        }

        Subscription::batch(subscriptions)
    }
}
fn theme_changes() -> impl iced::futures::Stream<Item = Message> {
    use iced::futures::{SinkExt, StreamExt};
    iced::stream::channel(
        4,
        |mut output: iced::futures::channel::mpsc::Sender<Message>| async move {
            let initial = tokio::task::spawn_blocking(|| dark_light::detect().ok())
                .await
                .ok()
                .flatten();
            if let Some(mode) = initial {
                let _ = output
                    .send(Message::OsTheme(mode == dark_light::Mode::Dark))
                    .await;
            }
            let watcher = tokio::task::spawn_blocking(dark_light::stream).await;
            if let Ok(Ok(mut stream)) = watcher {
                while let Some(mode) = stream.next().await {
                    if output
                        .send(Message::OsTheme(mode == dark_light::Mode::Dark))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            }
            std::future::pending::<()>().await;
        },
    )
}
pub fn run() -> qyroq_core::Result<()> {
    let started = Instant::now();
    let database = store::data_path()?;
    let store = Store::open(&database)?;
    let state = std::cell::RefCell::new(Some(App::new(store, database, started)?));
    iced::application(
        move || {
            (
                state.borrow_mut().take().expect("application boots once"),
                window::oldest().map(Message::Window),
            )
        },
        App::update,
        App::view,
    )
    .executor::<crate::executor::Executor>()
    .title("Qyroq")
    .theme(App::theme)
    .subscription(App::subscription)
    .style(|state: &App, _| iced::theme::Style {
        background_color: iced::Color::TRANSPARENT,
        text_color: state.tokens().text,
    })
    .settings(iced::Settings {
        default_text_size: 13.into(),
        ..Default::default()
    })
    .window(window::Settings {
        size: iced::Size::new(1280., 840.),
        min_size: Some(iced::Size::new(920., 640.)),
        transparent: true,
        blur: true,
        decorations: cfg!(target_os = "macos"),
        exit_on_close_request: false,
        platform_specific: platform_settings(),
        ..Default::default()
    })
    .centered()
    .run()?;
    Ok(())
}

fn platform_settings() -> window::settings::PlatformSpecific {
    #[cfg(target_os = "linux")]
    {
        window::settings::PlatformSpecific {
            application_id: "io.qyroq.Desktop".into(),
            ..Default::default()
        }
    }
    #[cfg(target_os = "macos")]
    {
        window::settings::PlatformSpecific {
            title_hidden: true,
            titlebar_transparent: true,
            fullsize_content_view: true,
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        window::settings::PlatformSpecific::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restores_session_and_native_profiles_without_creating_extra_sessions() {
        let root = std::env::temp_dir().join(format!(
            "qyroq-ui-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let database = root.join("qyroq.db");
        let store = Store::open(&database).unwrap();
        let session = store.create_session().unwrap();
        store
            .set_setting("current_session", &session.to_string())
            .unwrap();
        store.set_setting("native:service", "custom").unwrap();
        store
            .set_setting("native:custom:model", "local-test")
            .unwrap();
        store
            .set_setting("native:custom:endpoint", "http://127.0.0.1:1234/v1")
            .unwrap();
        store
            .set_setting("native:custom:models", r#"["local-test","alternate-test"]"#)
            .unwrap();
        store.set_setting("theme", "\"Light\"").unwrap();
        store.set_setting("ui:right", "closed").unwrap();
        let app = App::new(store, database.clone(), Instant::now()).unwrap();
        assert_eq!(app.session, session);
        assert_eq!(app.store.sessions().unwrap().len(), 1);
        assert_eq!(app.service, Service::Custom);
        assert_eq!(app.model, "local-test");
        assert_eq!(app.model_names, vec!["local-test", "alternate-test"]);
        assert_eq!(app.theme_mode, ThemeMode::Light);
        assert!(!app.right);
        assert!(app.key.is_empty());
        drop(app);
        let app = App::new(Store::open(&database).unwrap(), database, Instant::now()).unwrap();
        assert_eq!(app.store.sessions().unwrap().len(), 1);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn model_failure_stays_in_its_chat() {
        let path = std::env::temp_dir().join(format!("qyroq-chat-status-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        let database = path.join("state.db");
        let store = Store::open(&database).unwrap();
        let first = store.create_session().unwrap();
        store
            .set_setting("current_session", &first.to_string())
            .unwrap();
        let run = store.begin_run(first, "test").unwrap();
        store.fail_run(run, false, "Model unavailable").unwrap();
        let mut app = App::new(store, database, Instant::now()).unwrap();
        assert_eq!(app.status, "Model unavailable");
        let _ = app.update(Message::NewAgent);
        let second = app.session;
        assert_eq!(app.status, "Ready");
        let _ = app.update(Message::SelectAgent(first));
        assert_eq!(app.status, "Model unavailable");
        let _ = app.update(Message::SelectAgent(second));
        assert_eq!(app.status, "Ready");
        drop(app);
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn agents_can_be_renamed_and_keep_their_own_provider() {
        let root = std::env::temp_dir().join(format!(
            "qyroq-agents-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let database = root.join("qyroq.db");
        let store = Store::open(&database).unwrap();
        let first = store.create_session().unwrap();
        let second = store.create_session().unwrap();
        store
            .set_setting(
                "native:profiles",
                r#"[{"id":1,"service":"Custom","endpoint":"http://127.0.0.1:1234/v1","endpoints":["http://127.0.0.1:1234/v1"],"model":"local-test","models":["local-test"]},{"id":2,"service":"Custom","endpoint":"http://127.0.0.1:5678/v1","endpoints":["http://127.0.0.1:5678/v1"],"model":"alternate-test","models":["alternate-test"]}]"#,
            )
            .unwrap();
        store.set_setting("native:profile", "1").unwrap();
        store.set_session_profile(first, Some(1)).unwrap();
        store.set_session_profile(second, Some(2)).unwrap();
        store
            .set_setting("current_session", &first.to_string())
            .unwrap();
        let mut app = App::new(store, database.clone(), Instant::now()).unwrap();
        assert_eq!(app.agents.len(), 2);
        assert_eq!(app.agents[0].title, format!("Agent {second}"));
        assert_eq!(app.model, "local-test");
        let _ = app.update(Message::SelectAgent(second));
        assert_eq!(app.session, second);
        assert_eq!(app.model, "alternate-test");
        assert_eq!(app.endpoint, "http://127.0.0.1:5678/v1");
        for _ in 0..3 {
            let _ = app.update(Message::SelectAgent(second));
        }
        assert_eq!(app.renaming, Some(second));
        let _ = app.update(Message::RenameText("Kucing".into()));
        let _ = app.update(Message::RenameCommit);
        assert_eq!(
            app.store
                .sessions()
                .unwrap()
                .into_iter()
                .find(|s| s.id == second)
                .unwrap()
                .title,
            "Kucing"
        );
        let _ = app.update(Message::NewAgent);
        let agents = app.store.sessions().unwrap();
        assert_eq!(agents.len(), 3);
        let created = agents.iter().find(|s| s.id == app.session).unwrap().clone();
        assert!(created.title.starts_with("Agent "));
        assert_eq!(created.profile_id, Some(2));
        let _ = app.update(Message::SelectAgent(second));
        assert_eq!(app.model, "alternate-test");
        let _ = app.update(Message::ChooseModel(ModelChoice {
            profile: 1,
            model: "local-test".into(),
        }));
        assert_eq!(app.model, "local-test");
        assert_eq!(
            app.agents
                .iter()
                .find(|s| s.id == second)
                .unwrap()
                .profile_id,
            Some(1)
        );
        let _ = app.update(Message::SelectAgent(first));
        assert_eq!(app.model, "local-test");
        let _ = app.update(Message::SelectAgent(second));
        assert_eq!(app.model, "local-test");
        // Triple-click renames; fewer clicks on the active agent do not.
        let _ = app.update(Message::SelectAgent(second));
        assert_eq!(app.renaming, None);
        let _ = app.update(Message::SelectAgent(second));
        assert_eq!(app.renaming, Some(second));
        let _ = app.update(Message::RenameCancel);
        assert_eq!(app.renaming, None);
        drop(app);
        let app = App::new(Store::open(&database).unwrap(), database, Instant::now()).unwrap();
        assert_eq!(
            app.store
                .sessions()
                .unwrap()
                .into_iter()
                .find(|s| s.id == second)
                .unwrap()
                .title,
            "Kucing"
        );
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn agents_can_be_deleted_from_the_list() {
        let root = std::env::temp_dir().join(format!(
            "qyroq-agents-delete-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let database = root.join("qyroq.db");
        let store = Store::open(&database).unwrap();
        let first = store.create_session().unwrap();
        let second = store.create_session().unwrap();
        let third = store.create_session().unwrap();
        store
            .set_setting("current_session", &second.to_string())
            .unwrap();
        let mut app = App::new(store, database.clone(), Instant::now()).unwrap();
        assert_eq!(app.agents.len(), 3);
        assert_eq!(app.session, second);
        // Hover reveals the delete affordance; right-click opens the menu.
        let _ = app.update(Message::AgentHover(Some(third)));
        assert_eq!(app.hovered_agent, Some(third));
        let _ = app.update(Message::AgentMenu(Some(third)));
        assert_eq!(app.agent_menu, Some(third));
        let _ = app.update(Message::RenameAgent(third));
        assert_eq!(app.renaming, Some(third));
        assert_eq!(app.agent_menu, None);
        let _ = app.update(Message::RenameCancel);
        // Delete a non-active agent: session does not move.
        let _ = app.update(Message::DeleteAgent(third));
        assert_eq!(app.store.sessions().unwrap().len(), 2);
        assert_eq!(app.session, second);
        // Delete the active agent: session moves to a remaining agent.
        let _ = app.update(Message::DeleteAgent(second));
        assert_eq!(app.store.sessions().unwrap().len(), 1);
        assert_eq!(app.session, first);
        // Delete the last agent: a fresh one is created, never zero.
        let _ = app.update(Message::DeleteAgent(first));
        let remaining = app.store.sessions().unwrap();
        assert_eq!(remaining.len(), 1);
        assert!(remaining[0].title.starts_with("Agent "));
        assert_eq!(app.session, remaining[0].id);
        assert!(app.store.messages(app.session).unwrap().is_empty());
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hybrid_switch_codespaces_starts_setup_when_repo_set() {
        let root = std::env::temp_dir().join(format!(
            "qyroq-hybrid-codespaces-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let database = root.join("qyroq.db");
        let store = Store::open(&database).unwrap();
        let mut app = App::new(store, database.clone(), Instant::now()).unwrap();
        let _ = app.update(Message::HybridCloud("codespaces".into()));
        assert_eq!(app.hybrid_cloud, "codespaces");
        assert_eq!(app.hybrid_repo, qyroq_core::hybrid::CODESPACES_DEFAULT_REPO);
        let _ = app.update(Message::HybridSwitch(true));
        assert!(matches!(app.hybrid, HybridState::Preparing));
        assert!(!app.hybrid_popup);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hybrid_switch_opens_setup_form_without_credentials() {
        let root = std::env::temp_dir().join(format!(
            "qyroq-hybrid-switch-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let database = root.join("qyroq.db");
        let store = Store::open(&database).unwrap();
        let mut app = App::new(store, database.clone(), Instant::now()).unwrap();
        assert!(matches!(app.hybrid, HybridState::Off));
        let _ = app.update(Message::HybridSwitch(true));
        assert!(app.hybrid_popup);
        let _ = app.update(Message::HybridSwitch(false));
        assert!(!app.hybrid_popup);
        assert!(matches!(app.hybrid, HybridState::Off));
        // Right-click on a bubble opens its menu; Copy closes it again.
        store_bubble(&mut app);
        let _ = app.update(Message::BubbleMenu(Some(0)));
        assert_eq!(app.bubble_menu, Some(0));
        let _ = app.update(Message::CopyBubble(0));
        assert_eq!(app.bubble_menu, None);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn store_bubble(app: &mut App) {
        let run = app
            .store
            .begin_run(app.session, "hello")
            .expect("seed bubble");
        app.store
            .complete_run(
                run,
                &qyroq_core::provider::Reply {
                    content: "Hello there".into(),
                    input_tokens: 1,
                    output_tokens: 1,
                    metered: false,
                },
            )
            .expect("seed reply");
        app.reload().expect("reload bubbles");
        assert_eq!(app.bubbles.len(), 2);
    }

    #[test]
    fn bubble_keeps_raw_text_for_copy() {
        let agent = Bubble::new(ChatMessage {
            role: "assistant".into(),
            content: "Hello **world**".into(),
        });
        assert_eq!(agent.raw, "Hello **world**");
        assert_eq!(agent.editor.text(), "Hello **world**");
        let user = Bubble::new(ChatMessage {
            role: "user".into(),
            content: "hi there".into(),
        });
        assert_eq!(user.raw, "hi there");
        assert_eq!(user.editor.text(), "hi there");
        let with_reasoning = Bubble::new(ChatMessage {
            role: "assistant".into(),
            content: "<think>private</think>visible answer".into(),
        });
        assert_eq!(with_reasoning.raw, "visible answer");
        assert_eq!(with_reasoning.reasoning, "private");
    }

    #[test]
    fn bubble_text_is_selectable_but_read_only() {
        let root = std::env::temp_dir().join(format!(
            "qyroq-bubble-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let database = root.join("qyroq.db");
        let store = Store::open(&database).unwrap();
        let session = store.create_session().unwrap();
        store.begin_run(session, "Hello **world**").unwrap();
        let mut app = App::new(store, database.clone(), Instant::now()).unwrap();
        assert_eq!(app.bubbles.len(), 1);
        assert_eq!(app.bubbles[0].editor.text(), "Hello **world**");
        // Typing into a bubble is dropped: the text is read-only.
        let _ = app.update(Message::BubbleEdit(
            0,
            text_editor::Action::Edit(text_editor::Edit::Insert('X')),
        ));
        assert_eq!(app.bubbles[0].editor.text(), "Hello **world**");
        // Selection still goes through.
        let _ = app.update(Message::BubbleEdit(0, text_editor::Action::SelectAll));
        assert_eq!(app.bubbles[0].editor.text(), "Hello **world**");
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hybrid_column_button_opens_popover_without_switching() {
        let root = std::env::temp_dir().join(format!(
            "qyroq-hybrid-column-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let database = root.join("qyroq.db");
        let store = Store::open(&database).unwrap();
        let mut app = App::new(store, database.clone(), Instant::now()).unwrap();
        assert!(matches!(app.hybrid, HybridState::Off));
        // The Hybrid column button only opens the popover; it does not switch.
        let _ = app.update(Message::HybridMenu(true));
        assert!(app.hybrid_popup);
        assert!(matches!(app.hybrid, HybridState::Off));
        // Flipping the switch inside the popover without credentials keeps the
        // popover open on the setup form.
        let _ = app.update(Message::HybridSwitch(true));
        assert!(app.hybrid_popup);
        assert!(matches!(app.hybrid, HybridState::Off));
        let _ = app.update(Message::HybridMenu(false));
        assert!(!app.hybrid_popup);
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn composer_text_menu_cut_copy_paste_select_all() {
        let root = std::env::temp_dir().join(format!(
            "qyroq-text-menu-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let database = root.join("qyroq.db");
        let store = Store::open(&database).unwrap();
        let mut app = App::new(store, database.clone(), Instant::now()).unwrap();
        app.editor = text_editor::Content::with_text("hello world");
        // Right-click opens the menu.
        let _ = app.update(Message::TextMenu(TextTarget::Composer, true));
        assert!(app.editor_menu);
        assert!(!app.terminal_menu);
        // Select All selects the whole text.
        let _ = app.update(Message::TextSelectAll(TextTarget::Composer));
        assert!(!app.editor_menu);
        assert_eq!(app.editor.selection().as_deref(), Some("hello world"));
        // Copy leaves the text untouched.
        let _ = app.update(Message::TextCopy(TextTarget::Composer));
        assert_eq!(app.editor.text(), "hello world");
        // Cut removes the selection (the clipboard write itself is a task).
        let _ = app.update(Message::TextCut(TextTarget::Composer));
        assert_eq!(app.editor.text(), "");
        // Paste inserts at the cursor.
        let _ = app.update(Message::TextPasted(
            TextTarget::Composer,
            Some("hello".to_string()),
        ));
        assert_eq!(app.editor.text(), "hello");
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }
}
