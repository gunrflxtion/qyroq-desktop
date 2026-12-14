use super::{App, Message};
use crate::theme;
use iced::{
    Element, Length, Task,
    widget::{Space, button, column, row, text, text_input, toggler},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug)]
pub enum Server {
    Mcp,
    Lsp,
}

impl Server {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Mcp => "mcp:stdio",
            Self::Lsp => "lsp:stdio",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Mcp => "MCP",
            Self::Lsp => "LSP",
        }
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub(super) struct Config {
    pub(super) enabled: bool,
    pub(super) command: String,
    pub(super) arguments: Vec<String>,
}

pub(super) struct Settings {
    saved: Config,
    enabled: bool,
    command: String,
    arguments: String,
    status: String,
    test_id: u64,
    testing: bool,
}

#[derive(Debug, Clone)]
pub enum Action {
    Enabled(bool),
    Command(String),
    Arguments(String),
    Save,
    Test,
    Tested(u64, Result<String, String>),
}

impl Config {
    fn argv(&self) -> Vec<String> {
        std::iter::once(self.command.clone())
            .chain(self.arguments.iter().cloned())
            .collect()
    }
}

impl Settings {
    pub(super) fn from_saved(saved: Config) -> Self {
        Self {
            enabled: saved.enabled,
            command: saved.command.clone(),
            arguments: serde_json::to_string(&saved.arguments).unwrap_or_else(|_| "[]".into()),
            saved,
            status: String::new(),
            test_id: 0,
            testing: false,
        }
    }

    pub(super) fn active_argv(&self) -> Vec<String> {
        if self.saved.enabled {
            self.saved.argv()
        } else {
            Vec::new()
        }
    }

    fn draft(&self) -> Result<Config, String> {
        let command = self.command.trim();
        let arguments = if self.arguments.trim().is_empty() {
            Vec::new()
        } else {
            serde_json::from_str::<Vec<String>>(&self.arguments)
                .map_err(|_| "Enter arguments as a JSON array of strings.".to_owned())?
        };
        if command.contains('\0')
            || command.len() > 16384
            || arguments.len() > 63
            || arguments
                .iter()
                .any(|arg| arg.contains('\0') || arg.len() > 16384)
        {
            return Err("Invalid server command or arguments.".into());
        }
        if self.enabled && command.is_empty() {
            return Err("Enter a server executable before enabling this server.".into());
        }
        Ok(Config {
            enabled: self.enabled,
            command: command.into(),
            arguments,
        })
    }
}

impl App {
    pub(super) fn update_server(&mut self, server: Server, action: Action) -> Task<Message> {
        let settings = match server {
            Server::Mcp => &mut self.mcp,
            Server::Lsp => &mut self.lsp,
        };
        match action {
            Action::Enabled(enabled) => {
                settings.enabled = enabled;
                settings.status = "Unsaved changes".into();
            }
            Action::Command(command) => {
                settings.command = command;
                settings.test_id += 1;
                settings.testing = false;
                settings.status = "Unsaved changes".into();
            }
            Action::Arguments(arguments) => {
                settings.arguments = arguments;
                settings.test_id += 1;
                settings.testing = false;
                settings.status = "Unsaved changes".into();
            }
            Action::Save => {
                let saved = settings.draft().and_then(|draft| {
                    let json = serde_json::to_string(&draft).map_err(|error| error.to_string())?;
                    self.store
                        .set_setting(server.key(), &json)
                        .map_err(|error| error.to_string())?;
                    Ok(draft)
                });
                match saved {
                    Ok(saved) => {
                        settings.status = format!(
                            "{} {}",
                            server.name(),
                            if saved.enabled { "enabled" } else { "disabled" }
                        );
                        settings.saved = saved;
                    }
                    Err(error) => settings.status = error,
                }
            }
            Action::Test if !settings.testing => {
                let config = match settings.draft() {
                    Ok(config) if !config.command.is_empty() => config,
                    Ok(_) => {
                        settings.status = "Enter a server executable first.".into();
                        return Task::none();
                    }
                    Err(error) => {
                        settings.status = error;
                        return Task::none();
                    }
                };
                settings.test_id += 1;
                let id = settings.test_id;
                let workspace = self.workspace.clone();
                settings.testing = true;
                settings.status = "Connecting…".into();
                return Task::perform(
                    async move {
                        let argv = config.argv();
                        tokio::time::timeout(
                            std::time::Duration::from_secs(25),
                            probe(server, &workspace, &argv),
                        )
                        .await
                        .map_err(|_| format!("{} connection timed out", server.name()))?
                    },
                    move |result| Message::Server(server, Action::Tested(id, result)),
                );
            }
            Action::Tested(id, result) if id == settings.test_id => {
                settings.testing = false;
                settings.status = result.unwrap_or_else(|error| error);
            }
            _ => {}
        }
        Task::none()
    }

    pub(super) fn server_settings(&self, server: Server) -> Element<'_, Message> {
        let settings = match server {
            Server::Mcp => &self.mcp,
            Server::Lsp => &self.lsp,
        };
        let tokens = self.tokens();
        let (command_hint, args_hint) = match server {
            Server::Mcp => ("python3", r#"["./mcp_server.py"]"#),
            Server::Lsp => ("rust-analyzer", "[]"),
        };
        column![
            toggler(settings.enabled)
                .label(format!("Enable {}", server.name()))
                .on_toggle(move |value| Message::Server(server, Action::Enabled(value))),
            text("Server executable").size(13),
            text_input(command_hint, &settings.command)
                .on_input(move |value| Message::Server(server, Action::Command(value)))
                .style(theme::input)
                .padding(10),
            text("Arguments (JSON array)").size(13),
            text_input(args_hint, &settings.arguments)
                .on_input(move |value| Message::Server(server, Action::Arguments(value)))
                .style(theme::input)
                .padding(10),
            text("Local stdio server · Runs in the workspace sandbox without network access.")
                .size(11)
                .color(tokens.muted),
            row![
                button(if settings.testing {
                    "Testing…"
                } else {
                    "Test Connection"
                })
                .style(theme::outlined)
                .padding([9, 14])
                .on_press_maybe(
                    (!settings.testing).then_some(Message::Server(server, Action::Test))
                ),
                Space::new().width(Length::Fill),
                button("Save")
                    .style(theme::primary)
                    .padding([9, 20])
                    .on_press(Message::Server(server, Action::Save)),
            ],
            text(&settings.status).size(12).color(tokens.secondary),
        ]
        .spacing(12)
        .max_width(480)
        .into()
    }
}

async fn probe(
    server: Server,
    workspace: &std::path::Path,
    argv: &[String],
) -> Result<String, String> {
    use qyroq_core::{integrations, tools::Call};
    let result = match server {
        Server::Mcp => integrations::mcp(workspace, argv, None).await,
        Server::Lsp => {
            integrations::lsp(
                workspace,
                argv,
                &Call {
                    name: "lsp.info".into(),
                    arguments: serde_json::json!({}),
                },
            )
            .await
        }
    }
    .map_err(|error| error.to_string())?;
    let value: serde_json::Value =
        serde_json::from_str(&result).map_err(|error| error.to_string())?;
    match server {
        Server::Mcp => {
            let tools = value["tools"]
                .as_array()
                .ok_or("MCP server did not return a tool list")?;
            let names = tools
                .iter()
                .filter_map(|tool| tool["name"].as_str())
                .take(12)
                .map(|name| name.chars().take(64).collect::<String>())
                .collect::<Vec<_>>()
                .join(", ");
            Ok(format!("Connected · {} tools\n{names}", tools.len()))
        }
        Server::Lsp => {
            let name = value
                .pointer("/serverInfo/name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("Language server");
            let supported: Vec<_> = [
                ("hoverProvider", "Hover"),
                ("definitionProvider", "Definition"),
                ("completionProvider", "Completion"),
                ("diagnosticProvider", "Pull diagnostics"),
            ]
            .into_iter()
            .filter_map(|(key, label)| {
                let value = &value["capabilities"][key];
                (value.as_bool() == Some(true) || value.is_object()).then_some(label)
            })
            .collect();
            Ok(format!(
                "Connected · {}\n{}",
                name.chars().take(80).collect::<String>(),
                supported.join(", ")
            ))
        }
    }
}
