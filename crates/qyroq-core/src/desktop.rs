pub(crate) mod routines;
mod window;
use crate::{Result, tools::Call};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    process::Stdio,
    time::Duration,
};
use zbus::{Connection, Proxy, zvariant::OwnedObjectPath};

pub const CATALOG: &str = "desktop.apps {query?,offset?}; desktop.open {app}; desktop.search {app:'Telegram',query}; desktop.inspect {app,window?,query?,offset?}; desktop.read {id}; desktop.activate {id,action?,recipient?}; desktop.type {id,text}; desktop.press {id,key:'Enter',recipient?}. For Telegram searches use desktop.search directly. It opens or reuses Telegram, sets the search text, and reads exposed matches in one approval. Use exact app names and element IDs returned by desktop tools. desktop.press sends a prepared draft to the named recipient; omit recipient for Enter in apps with no recipient (e.g. Calculator). Inspect again when the view changes. Use a separate approved action to send or post. For websites use browser tools. When accessible controls are unavailable on X11 use desktop.scan {window,expect?,vision?} with an exact title for OCR word centers, desktop.close {window} requests graceful close, desktop.click {window,x,y}, desktop.input {window,text} for a focused non-sensitive field or desktop.key {window,key} for Tab, Return, Escape, BackSpace, Left, Right, Up, Down, space. After input verify the expected visible phrase with expect. For icons or layout request vision:true only on non-sensitive windows with a vision model. An observation alone does not prove delivery. Never enter credentials.";

const REGISTRY: &str = "org.a11y.atspi.Registry";
const ROOT: &str = "/org/a11y/atspi/accessible/root";
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const ACTION: &str = "org.a11y.atspi.Action";
const TEXT: &str = "org.a11y.atspi.Text";
const EDITABLE: &str = "org.a11y.atspi.EditableText";
const COMPONENT: &str = "org.a11y.atspi.Component";
const ACTIVE: usize = 1;
const DEFUNCT: usize = 6;
const EDITABLE_STATE: usize = 7;
const ENABLED: usize = 8;
const FOCUSED: usize = 12;
const SHOWING: usize = 25;
type Reference = (String, OwnedObjectPath);

#[derive(Default)]
pub struct Desktop {
    pub(crate) screenshot: Option<crate::provider::vision::ImageInput>,
    saved_id: Option<u64>,
    approved_window: Option<Value>,
    pending_windows: HashMap<(u64, u64), String>,
    bus: Option<Connection>,
    app: Option<Reference>,
    nodes: HashMap<u64, Target>,
    next_id: u64,
    pub(crate) refresh_app: Option<String>,
    draft: Option<(Reference, String)>,
}

#[derive(Debug)]
pub(crate) struct TargetChanged;
impl std::fmt::Display for TargetChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Target changed before dispatch. No action ran. Inspect again and verify the intended recipient before selecting a fresh ID.")
    }
}
impl std::error::Error for TargetChanged {}

struct Target {
    object: Reference,
    app: String,
    window: Reference,
    window_name: String,
    name: String,
    role: String,
}

async fn proxy<'a>(
    bus: &Connection,
    object: &'a Reference,
    interface: &'static str,
) -> Result<Proxy<'a>> {
    Ok(zbus::proxy::Builder::new(bus)
        .destination(object.0.as_str())?
        .path(object.1.as_str())?
        .interface(interface)?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await?)
}

async fn details(bus: &Connection, object: &Reference) -> Result<(String, String, Vec<u32>)> {
    let object = proxy(bus, object, ACCESSIBLE).await?;
    Ok((
        object.get_property("Name").await?,
        object.call("GetRoleName", &()).await?,
        object.call("GetState", &()).await?,
    ))
}

// Best-effort read of an element's visible text through the AT-SPI Text
// interface. Most elements (containers, buttons) do not implement it, so
// any failure just means "no text". Capped at 200 chars to keep inspect
// rows small; the full text stays one desktop.read away.
async fn element_text(bus: &Connection, object: &Reference) -> Option<String> {
    let p = proxy(bus, object, TEXT).await.ok()?;
    let count: i32 = p.get_property("CharacterCount").await.ok()?;
    if count <= 0 {
        return None;
    }
    let text: String = p.call("GetText", &(0i32, count.clamp(0, 200))).await.ok()?;
    let text = text.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.chars().take(200).collect())
    }
}

fn state(states: &[u32], bit: usize) -> bool {
    states
        .get(bit / 32)
        .is_some_and(|word| word & (1 << (bit % 32)) != 0)
}

pub(crate) fn app_matches(requested: &str, actual: &str) -> bool {
    let normalize = |name: &str| {
        name.to_lowercase()
            .trim_end_matches(".desktop")
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
    };
    let requested = normalize(requested);
    let actual = normalize(actual);
    let family = |name: &str| match name {
        "firefox" | "firefoxesr" | "firefoxbin" | "orgmozillafirefox" => "firefox",
        "chrome" | "googlechrome" | "googlechromestable" | "comgooglechrome" => "chrome",
        "telegram" | "telegramdesktop" | "orgtelegramdesktop" => "telegram",
        "discord" | "comdiscordappdiscord" => "discord",
        // BUG-07: GNOME Calculator registers as "gnome-calculator", so
        // asking to inspect "calculator" never matched and the run died
        // on desktop.inspect. Same shape for other common apps.
        "calculator" | "gnomecalculator" | "orggnomecalculator" | "kcalc" | "qalculate"
        | "qalculategtk" => "calculator",
        "files" | "nautilus" | "orggnomenautilus" => "files",
        "terminal" | "gnometerminal" | "orggnometerminal" | "kgx" | "console" => "terminal",
        _ => "",
    };
    (!requested.is_empty() && requested == actual)
        || (!family(&requested).is_empty() && family(&requested) == family(&actual))
        // An app whose accessible name carries a vendor prefix
        // ("gnome-calculator") still matches the plain name ("calculator").
        || (requested.len() >= 4 && actual.ends_with(&requested))
}

fn field<'a>(call: &'a Call, key: &str) -> Result<&'a str> {
    call.arguments[key]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("Missing {key}").into())
}

fn node_id(call: &Call) -> Result<u64> {
    call.arguments["id"]
        .as_u64()
        .ok_or_else(|| "Enter an element ID from desktop.inspect".into())
}

fn launchers(app: &str) -> Vec<String> {
    match app.to_ascii_lowercase().as_str() {
        "calculator" | "kalkulator" => vec![
            "org.gnome.Calculator.desktop".into(),
            "mate-calc.desktop".into(),
            "galculator.desktop".into(),
        ],
        "telegram" | "telegramdesktop" => vec![
            "org.telegram.desktop.desktop".into(),
            "telegramdesktop.desktop".into(),
            "telegram.desktop".into(),
        ],
        "discord" => vec![
            "com.discordapp.Discord.desktop".into(),
            "discord.desktop".into(),
            "discord_discord.desktop".into(),
        ],
        "firefox" => vec![
            "firefox.desktop".into(),
            "org.mozilla.firefox.desktop".into(),
            "firefox_firefox.desktop".into(),
        ],
        "chrome" | "google chrome" => vec![
            "google-chrome.desktop".into(),
            "com.google.Chrome.desktop".into(),
        ],
        _ if app.ends_with(".desktop")
            && app
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)) =>
        {
            vec![app.into()]
        }
        _ => vec![],
    }
}

fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![];
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.push(
            std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .filter(|dir| dir.is_absolute())
                .unwrap_or_else(|| home.join(".local/share")),
        );
        dirs.push(home.join(".local/share/flatpak/exports/share"));
    }
    let data_dirs =
        std::env::var_os("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.extend(std::env::split_paths(&data_dirs).filter(|dir| dir.is_absolute()));
    dirs.extend([
        PathBuf::from("/var/lib/flatpak/exports/share"),
        PathBuf::from("/var/lib/snapd/desktop"),
    ]);
    dirs.into_iter()
        .map(|dir| dir.join("applications"))
        .collect()
}

fn installed_launcher(app: &str) -> Result<PathBuf> {
    let dirs = application_dirs();
    for id in launchers(app) {
        for dir in &dirs {
            let path = dir.join(&id);
            if path.is_file() {
                return Ok(path);
            }
        }
    }
    Err(format!("No installed launcher for {app}. Use Telegram, Discord, Firefox, Chrome, or an installed .desktop ID.").into())
}

pub(crate) fn launch_request(prompt: &str) -> Option<Call> {
    let (verb, app) = prompt.trim().split_once(' ')?;
    if !matches!(
        verb.to_ascii_lowercase().as_str(),
        "buka" | "open" | "launch"
    ) {
        return None;
    }
    let app = app.trim();
    let app = match app.split_once(' ') {
        Some((prefix, rest))
            if prefix.eq_ignore_ascii_case("aplikasi") || prefix.eq_ignore_ascii_case("app") =>
        {
            rest.trim()
        }
        _ => app,
    };
    let app = if app.eq_ignore_ascii_case("crome") {
        "Chrome"
    } else {
        app
    };
    let app = if launchers(app).is_empty() {
        let mut matches = available_launchers(&app.to_lowercase())
            .into_iter()
            .filter(|entry| {
                entry["name"]
                    .as_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case(app))
            });
        let entry = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        entry["id"].as_str()?.to_owned()
    } else {
        app.to_owned()
    };
    Some(Call {
        name: "desktop.open".into(),
        arguments: json!({"app":app}),
    })
}

fn available_launchers(query: &str) -> Vec<Value> {
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for dir in application_dirs() {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let id = entry.file_name().to_string_lossy().into_owned();
            if !id.ends_with(".desktop") || !seen.insert(id.clone()) {
                continue;
            }
            if !entry
                .metadata()
                .is_ok_and(|meta| meta.is_file() && meta.len() <= 64 * 1024)
            {
                continue;
            }
            let Ok(file) = std::fs::read_to_string(entry.path()) else {
                continue;
            };
            let fields: Vec<_> = file
                .lines()
                .skip_while(|line| *line != "[Desktop Entry]")
                .skip(1)
                .take_while(|line| !line.starts_with('['))
                .collect();
            if fields.contains(&"Hidden=true") || fields.contains(&"NoDisplay=true") {
                continue;
            }
            let Some(name) = fields.iter().find_map(|field| field.strip_prefix("Name=")) else {
                continue;
            };
            if format!("{name} {id}").to_lowercase().contains(query) {
                result.push((name.chars().take(100).collect::<String>(), id));
            }
        }
    }
    result.sort_unstable();
    result
        .into_iter()
        .map(|(name, id)| json!({"name":name,"id":id}))
        .collect()
}

impl Desktop {
    pub(crate) fn element_app(&self, call: &Call) -> Option<String> {
        self.nodes.get(&node_id(call).ok()?).map(|n| n.app.clone())
    }
    async fn connection(&mut self) -> Result<Connection> {
        if let Some(bus) = &self.bus {
            return Ok(bus.clone());
        }
        let session = Connection::session().await?;
        let launcher =
            Proxy::new(&session, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus").await?;
        let address: String = launcher.call("GetAddress", &()).await?;
        let bus = zbus::connection::Builder::address(address.as_str())?
            .build()
            .await?;
        self.bus = Some(bus.clone());
        Ok(bus)
    }

    async fn running_apps(bus: &Connection) -> Result<Vec<(String, Reference)>> {
        let registry = Proxy::new(bus, REGISTRY, ROOT, ACCESSIBLE).await?;
        let entries: Vec<Reference> = registry.call("GetChildren", &()).await?;
        let mut result = vec![];
        for entry in entries.into_iter().take(128) {
            let item = async {
                let node = proxy(bus, &entry, ACCESSIBLE).await?;
                let name: String = node.get_property("Name").await?;
                let children: Vec<Reference> = node.call("GetChildren", &()).await?;
                let children = children.len();
                Ok::<_, crate::Error>((name, children))
            };
            if let Ok(Ok((name, children))) =
                tokio::time::timeout(Duration::from_millis(250), item).await
                && children > 0
                && !name.is_empty()
            {
                result.push((name, entry));
            }
        }
        Ok(result)
    }

    pub(crate) fn pending_window(&self) -> Option<&str> {
        self.pending_windows.values().next().map(String::as_str)
    }

    fn record_window_action(&mut self, operation: &str, target: &Value) -> Result<()> {
        let key = (
            target["pid"].as_u64().ok_or("Missing process ID")?,
            target["id"].as_str().ok_or("Missing window ID")?.parse()?,
        );
        if operation == "desktop.scan" {
            self.pending_windows.remove(&key);
        } else {
            self.pending_windows.insert(
                key,
                target["window"]
                    .as_str()
                    .ok_or("Missing window title")?
                    .into(),
            );
        }
        Ok(())
    }

    pub async fn preview(&mut self, call: &Call) -> Result<Value> {
        self.approved_window = None;
        if matches!(
            call.name.as_str(),
            "desktop.scan" | "desktop.click" | "desktop.input" | "desktop.key" | "desktop.close"
        ) {
            let target = if call.name == "desktop.scan"
                && let Some((&(pid, id), _)) = self
                    .pending_windows
                    .iter()
                    .find(|(_, title)| call.arguments["window"].as_str() == Some(title.as_str()))
            {
                window::refreshed_scan(call, id, pid).await?
            } else {
                window::target(call).await?
            };
            self.approved_window = Some(target.clone());
            return Ok(target);
        }
        match call.name.as_str() {
            "desktop.saved" => self.saved_target().await,
            "desktop.calculate" => Ok(
                json!({"launcher":installed_launcher("Calculator")?,"purpose":"Type the sum, press Enter and verify the visible equation locally."}),
            ),
            "desktop.open" => Ok(json!({"launcher": installed_launcher(field(call, "app")?)?})),
            "desktop.search" => {
                let app = field(call, "app")?;
                let query = field(call, "query")?;
                if !app_matches(app, "Telegram")
                    || query.len() > 256
                    || query.trim().is_empty()
                    || query.chars().any(char::is_control)
                {
                    return Err("Use Telegram and enter a search query of up to 256 bytes.".into());
                }
                Ok(
                    json!({"application":"Telegram Desktop","purpose":"Search using the current Telegram session"}),
                )
            }
            "desktop.read" | "desktop.type" | "desktop.activate" | "desktop.press" => {
                let id = node_id(call)?;
                let node = self
                    .nodes
                    .get(&id)
                    .ok_or("Inspect the application again before using that element.")?;
                let draft = if matches!(call.name.as_str(), "desktop.activate" | "desktop.press") {
                    self.draft.as_ref().map(|(_, text)| text.as_str())
                } else {
                    None
                };
                Ok(
                    json!({"application":node.app,"window":node.window_name,"element":node.name,
                    "role":node.role,"last_draft":draft}),
                )
            }
            _ => Ok(Value::Null),
        }
    }

    async fn inspect(&mut self, bus: &Connection, call: &Call) -> Result<String> {
        let requested = field(call, "app")?;
        let mut matching = vec![];
        for attempt in 0..20 {
            matching = Self::running_apps(bus)
                .await?
                .into_iter()
                .filter(|(name, _)| app_matches(requested, name))
                .collect();
            if !matching.is_empty() || attempt == 19 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        if matching.is_empty() {
            return Err(format!("{requested} has no accessible controls yet. It may still be starting or need accessibility enabled. Check desktop.apps before opening another instance.").into());
        }
        let mut candidates = vec![];
        let requested_window = call.arguments["window"].as_str();
        for (app, object) in &matching {
            let windows: Vec<Reference> = proxy(bus, object, ACCESSIBLE)
                .await?
                .call("GetChildren", &())
                .await?;
            for window in windows.into_iter().take(12) {
                if window.0 != object.0 {
                    continue;
                }
                if let Ok((name, _, states)) = details(bus, &window).await
                    && !state(&states, DEFUNCT)
                    && requested_window.is_none_or(|requested| name == requested)
                {
                    candidates.push((
                        !state(&states, SHOWING),
                        !state(&states, ACTIVE),
                        app,
                        object,
                        window,
                    ));
                }
            }
        }
        candidates.sort_by_key(|entry| (entry.0, entry.1));
        let Some((_, _, app, object, window)) = candidates.into_iter().next() else {
            return Err(format!("{requested} is running, but the requested window is unavailable. Inspect again after it finishes opening.").into());
        };
        if self.app.as_ref() != Some(object) {
            self.draft = None;
        }
        self.app = Some(object.clone());
        self.nodes.clear();
        let mut pending = VecDeque::new();
        pending.push_back((window.clone(), window.clone(), 0));
        let query = call.arguments["query"]
            .as_str()
            .unwrap_or("")
            .to_lowercase();
        let offset = call.arguments["offset"].as_u64().unwrap_or(0).min(512) as usize;
        let mut matching = 0;
        let mut rows = vec![];
        let mut windows = HashMap::new();
        let mut visited = std::collections::HashSet::new();
        while let Some((entry, window, depth)) = pending.pop_front() {
            if visited.len() >= 512 || rows.len() >= 26 {
                break;
            }
            if !visited.insert(entry.clone()) || entry.0 != object.0 {
                continue;
            }
            let Ok((name, role, states)) = details(bus, &entry).await else {
                continue;
            };
            let window_name = windows
                .entry(window.clone())
                .or_insert_with(|| name.clone())
                .clone();
            if state(&states, DEFUNCT) {
                continue;
            }
            let visible = state(&states, SHOWING);
            let sensitive = role.eq_ignore_ascii_case("password text");
            let candidate = entry == window
                || (!name.is_empty()
                    || state(&states, EDITABLE_STATE)
                    || matches!(
                        role.as_str(),
                        "push button" | "text" | "entry" | "document web" | "link"
                    ));
            if visible
                && (call.arguments["composer_only"] != true
                    || state(&states, FOCUSED)
                    || routines::message_field(&name))
                && !sensitive
                && candidate
                && (query.is_empty()
                    || format!("{name} {role} {window_name}")
                        .to_lowercase()
                        .contains(&query))
            {
                matching += 1;
                if matching > offset {
                    self.next_id += 1;
                    let id = self.next_id;
                    let name: String = name.chars().take(150).collect();
                    let title: String = window_name.chars().take(120).collect();
                    let mut row = json!({"id":id,"name":name,"role":role,"window":title,"editable":state(&states, EDITABLE_STATE)});
                    if let Some(text) = element_text(bus, &entry).await {
                        row["text"] = json!(text);
                    }
                    rows.push(row);
                    self.nodes.insert(
                        id,
                        Target {
                            object: entry.clone(),
                            app: app.clone(),
                            window: window.clone(),
                            window_name,
                            name,
                            role,
                        },
                    );
                }
            }
            if depth < 24
                && let Ok(p) = proxy(bus, &entry, ACCESSIBLE).await
            {
                let children: zbus::Result<Vec<Reference>> = p.call("GetChildren", &()).await;
                if let Ok(children) = children {
                    pending.extend(
                        children
                            .into_iter()
                            .take(120)
                            .map(|child| (child, window.clone(), depth + 1)),
                    );
                }
            }
        }
        let next_offset = if rows.len() == 26 {
            Some(offset + 26)
        } else {
            None
        };
        Ok(json!({"app":app,"elements":rows,"next_offset":next_offset}).to_string())
    }

    async fn search_telegram(&mut self, call: &Call) -> Result<String> {
        self.preview(call).await?;
        let query = field(call, "query")?;
        let bus = self.connection().await?;
        if !Self::running_apps(&bus)
            .await?
            .iter()
            .any(|(name, _)| app_matches("Telegram", name))
        {
            let launcher = installed_launcher("Telegram")?;
            let launched = tokio::process::Command::new("gio")
                .arg("launch")
                .arg(launcher)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .status()
                .await?;
            if !launched.success() {
                return Err("The Telegram launcher failed.".into());
            }
        }
        let inspect = |query: &str| Call {
            name: "desktop.inspect".into(),
            arguments: json!({"app":"Telegram","query":query}),
        };
        self.inspect(&bus, &inspect("search")).await?;
        let mut fields = Vec::new();
        for target in self.nodes.values() {
            if !matches!(
                target.name.to_ascii_lowercase().as_str(),
                "search" | "search chats" | "search messages"
            ) || !matches!(target.role.as_str(), "text" | "entry")
            {
                continue;
            }
            let accessible = proxy(&bus, &target.object, ACCESSIBLE).await?;
            let interfaces: Vec<String> = accessible.call("GetInterfaces", &()).await?;
            if !interfaces.iter().any(|interface| interface == EDITABLE) {
                continue;
            }
            let (_, _, states) = details(&bus, &target.object).await?;
            if !state(&states, SHOWING) || state(&states, DEFUNCT) {
                continue;
            }
            fields.push((!state(&states, FOCUSED), &target.object));
        }
        fields.sort_by_key(|field| field.0);
        let Some((unfocused, field)) = fields.first() else {
            return Err("Telegram is open, but its search field is unavailable to accessibility. Bring Telegram to the foreground or use a signed-in Telegram Web tab.".into());
        };
        if fields.get(1).is_some_and(|other| other.0 == *unfocused) {
            return Err(
                "More than one Telegram search field is visible. Focus the intended field.".into(),
            );
        }
        let input = proxy(&bus, field, EDITABLE).await?;
        let changed: bool = input.call("SetTextContents", &(query,)).await?;
        if !changed {
            return Err("Telegram rejected the search text.".into());
        }
        let query_key = query.to_lowercase();
        for _ in 0..3 {
            tokio::time::sleep(Duration::from_millis(450)).await;
            let response = self.inspect(&bus, &inspect(query)).await?;
            let response: Value = serde_json::from_str(&response)?;
            let matches: Vec<&Value> = response["elements"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|row| {
                    row["editable"] == false
                        && row["role"] != "filler"
                        && row["name"]
                            .as_str()
                            .is_some_and(|name| name.to_lowercase().contains(&query_key))
                })
                .collect();
            if !matches.is_empty() {
                return Ok(json!({"search_entered":true,"matches":matches}).to_string());
            }
        }
        Ok(json!({"search_entered":true,"matches":[],
            "status":"Telegram accepted the search. No matching result was exposed by accessibility; the visible result list is unverified."}).to_string())
    }

    pub async fn execute(&mut self, call: &Call) -> Result<String> {
        if let Some(target) = self.approved_window.take() {
            let mut approved = call.clone();
            approved.arguments["window"] = target["window"].clone();
            let result = window::execute(&approved, &target, &mut self.screenshot).await?;
            if call.name != "desktop.close" {
                self.record_window_action(&call.name, &target)?;
            }
            return Ok(result);
        }
        if call.name == "desktop.saved" {
            return self.send_saved(call).await;
        }
        if call.name == "desktop.calculate" {
            return window::calculate(field(call, "expression")?).await;
        }
        if call.name == "desktop.search" {
            return self.search_telegram(call).await;
        }
        if call.name == "desktop.open" {
            let app = field(call, "app")?;
            if let Ok(bus) = self.connection().await
                && Self::running_apps(&bus)
                    .await?
                    .iter()
                    .any(|(name, _)| app_matches(app, name))
            {
                return Ok(format!(
                    "{app} is already running. Use desktop.inspect to work in its current window."
                ));
            }
            let launcher = installed_launcher(field(call, "app")?)?;
            let result = tokio::process::Command::new("gio")
                .arg("launch")
                .arg(&launcher)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .status()
                .await?;
            return if result.success() {
                Ok(format!(
                    "Launched {}. Inspect the application after it opens.",
                    launcher.file_name().unwrap_or_default().to_string_lossy()
                ))
            } else {
                Err("The desktop launcher did not open the application.".into())
            };
        }
        if call.name == "desktop.apps" {
            let query = call.arguments["query"]
                .as_str()
                .unwrap_or("")
                .to_lowercase();
            let apps = match self.connection().await {
                Ok(bus) => Self::running_apps(&bus).await.unwrap_or_default(),
                Err(_) => vec![],
            };
            let running: Vec<String> = apps
                .into_iter()
                .map(|(name, _)| name)
                .filter(|name| name.to_lowercase().contains(&query) || app_matches(&query, name))
                .collect();
            let installed = available_launchers(&query);
            let offset = call.arguments["offset"]
                .as_u64()
                .unwrap_or(0)
                .min(installed.len() as u64) as usize;
            let end = (offset + 40).min(installed.len());
            return Ok(json!({"running":running,"installed":&installed[offset..end],"next_offset":(end<installed.len()).then_some(end)}).to_string());
        }
        let bus = self
            .connection()
            .await
            .map_err(|e| format!("{}: AT-SPI accessibility bus unavailable: {e}", call.name))?;
        if call.name == "desktop.inspect" {
            return self.inspect(&bus, call).await;
        }
        let id = node_id(call)?;
        let target = self
            .nodes
            .get(&id)
            .ok_or("Inspect the application again before using that element.")?;
        // Everything up to this point is read-only. Retire the entire snapshot
        // before asking the coordinator for a fresh observation.
        let current = details(&bus, &target.object).await;
        let parent = details(&bus, &target.window).await;
        let states = match (current, parent) {
            (Ok((name, role, states)), Ok((window, _, window_states)))
                if name.chars().take(150).eq(target.name.chars())
                    && role == target.role
                    && window == target.window_name
                    && state(&states, SHOWING)
                    && state(&window_states, SHOWING)
                    && !state(&window_states, DEFUNCT)
                    && !state(&states, DEFUNCT)
                    && !role.eq_ignore_ascii_case("password text") =>
            {
                states
            }
            _ => {
                self.refresh_app = Some(target.app.clone());
                self.nodes.clear();
                return Err(TargetChanged.into());
            }
        };
        match call.name.as_str() {
            "desktop.read" => {
                let p = proxy(&bus, &target.object, TEXT).await?;
                let count: i32 = p.get_property("CharacterCount").await?;
                let text: String = p.call("GetText", &(0i32, count.clamp(0, 4096))).await?;
                Ok(text)
            }
            "desktop.activate" => {
                if !state(&states, ENABLED) {
                    return Err("The control is disabled.".into());
                }
                let p = proxy(&bus, &target.object, ACTION).await?;
                let actions: Vec<(String, String, String)> = p.call("GetActions", &()).await?;
                let requested = call.arguments["action"].as_str();
                let index = if let Some(requested) = requested {
                    actions
                        .iter()
                        .position(|action| action.0.eq_ignore_ascii_case(requested))
                } else if actions.len() == 1 {
                    Some(0)
                } else {
                    None
                };
                let Some(index) = index else {
                    return Ok(json!({"activated":false,"available_actions":actions.iter().map(|action| &action.0).collect::<Vec<_>>()} ).to_string());
                };
                let acted: bool = p.call("DoAction", &(index as i32,)).await?;
                if !acted {
                    return Err("The application rejected the action.".into());
                }
                self.draft = None;
                Ok("Activated the approved desktop control.".into())
            }
            "desktop.type" => {
                let text = field(call, "text")?;
                if text.len() > 4096
                    || text.chars().any(|c| c.is_control())
                    || !routines::editable(&bus, target, &states).await
                {
                    return Err(
                        "Use up to 4 KiB of plain single-line text in an editable field.".into(),
                    );
                }
                let p = proxy(&bus, &target.object, EDITABLE).await?;
                let typed: bool = p.call("SetTextContents", &(text,)).await?;
                if !typed {
                    return Err("The application rejected the text edit.".into());
                }
                self.draft = Some((target.object.clone(), text.to_owned()));
                Ok("Updated the approved text field.".into())
            }
            "desktop.press" => {
                if field(call, "key")? != "Enter"
                    || !routines::editable(&bus, target, &states).await
                {
                    return Err("Select an editable field and use Enter.".into());
                }
                // recipient is optional: a message send names its destination,
                // but plain Enter in apps with no recipient (e.g. Calculator)
                // must not fail. The draft-match check below is the real
                // guard: press only submits text approved via desktop.type.
                let recipient = call.arguments["recipient"].as_str().unwrap_or("");
                if !recipient.is_empty()
                    && (recipient.len() > 256 || recipient.chars().any(char::is_control))
                {
                    return Err("Specify the intended recipient in the approval request.".into());
                }
                let Some((draft_object, draft)) = &self.draft else {
                    return Err("Use the approved desktop.type action to prepare the draft before submitting it.".into());
                };
                let input = proxy(&bus, &target.object, TEXT).await?;
                let count: i32 = input.get_property("CharacterCount").await?;
                let current: String = input.call("GetText", &(0i32, count.clamp(0, 4097))).await?;
                if draft_object != &target.object || current != *draft {
                    return Err("The draft differs from the approved text. Inspect the field and prepare it again.".into());
                }
                let frame = proxy(&bus, &target.window, COMPONENT).await?;
                let _: zbus::Result<bool> = frame.call("GrabFocus", &()).await;
                let component = proxy(&bus, &target.object, COMPONENT).await?;
                let focused: bool = component.call("GrabFocus", &()).await?;
                let (_, _, current) = details(&bus, &target.object).await?;
                let (title, _, frame_state) = details(&bus, &target.window).await?;
                if !focused
                    || !state(&current, FOCUSED)
                    || !state(&frame_state, ACTIVE)
                    || title != target.window_name
                {
                    return Err(
                        "The approved input is not focused in the active application window."
                            .into(),
                    );
                }
                let keyboard = Proxy::new(
                    &bus,
                    REGISTRY,
                    "/org/a11y/atspi/registry/deviceeventcontroller",
                    "org.a11y.atspi.DeviceEventController",
                )
                .await?;
                let _: () = keyboard
                    .call("GenerateKeyboardEvent", &(0xff0di32, "", 3u32))
                    .await?;
                self.draft = None;
                Ok("Pressed Enter on the approved text field. Inspect the application to confirm the result.".into())
            }
            _ => Err("Unknown desktop tool.".into()),
        }
    }
}

#[cfg(test)]
mod pending_tests {
    use super::*;

    #[test]
    fn app_matches_plain_names_and_vendor_prefixes() {
        // BUG-07: GNOME Calculator registers as "gnome-calculator", so
        // asking to inspect "calculator" never matched and the run died.
        assert!(app_matches("calculator", "gnome-calculator"));
        assert!(app_matches("calculator", "org.gnome.Calculator"));
        assert!(app_matches("calculator", "Calculator"));
        assert!(app_matches("calculator", "kcalc"));
        assert!(app_matches("firefox", "Firefox"));
        assert!(app_matches("firefox", "org.mozilla.firefox"));
        assert!(app_matches("telegram", "Telegram Desktop"));
        assert!(app_matches("files", "Nautilus"));
        assert!(!app_matches("calculator", "firefox"));
        assert!(!app_matches("calc", "gnome-calculator"));
    }

    #[test]
    fn scan_must_match_process_and_window() {
        let mut desktop = Desktop::default();
        let target = |pid, id| serde_json::json!({"pid":pid,"id":id,"window":"Chat"});
        desktop
            .record_window_action("desktop.click", &target(1, "2"))
            .unwrap();
        for other in [target(2, "2"), target(1, "3")] {
            desktop
                .record_window_action("desktop.scan", &other)
                .unwrap();
            assert_eq!(desktop.pending_window(), Some("Chat"));
        }
        desktop
            .record_window_action("desktop.scan", &target(1, "2"))
            .unwrap();
        assert_eq!(desktop.pending_window(), None);
    }
}
