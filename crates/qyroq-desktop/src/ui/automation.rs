use super::{App, Message};
use crate::theme;
use iced::{
    Element, Length, Task,
    widget::{Space, button, column, pick_list, row, text, text_input},
};
use qyroq_core::{
    automation::{self, LastRun, Schedule, Step, Workflow},
    tools::Call,
};
use serde_json::json;
use std::{path::PathBuf, sync::mpsc};
use tokio::sync::watch;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Operation {
    #[default]
    ListFiles,
    ReadFile,
    SearchFiles,
    WriteFile,
    GitStatus,
    GitDiff,
}

impl Operation {
    const ALL: [Self; 6] = [
        Self::ListFiles,
        Self::ReadFile,
        Self::SearchFiles,
        Self::WriteFile,
        Self::GitStatus,
        Self::GitDiff,
    ];

    fn tool(self) -> &'static str {
        match self {
            Self::ListFiles => "file.list",
            Self::ReadFile => "file.read",
            Self::SearchFiles => "file.search",
            Self::WriteFile => "file.write",
            Self::GitStatus => "git.status",
            Self::GitDiff => "git.diff",
        }
    }

    fn uses_path(self) -> bool {
        !matches!(self, Self::GitStatus | Self::GitDiff)
    }

    fn extra(self) -> Option<&'static str> {
        match self {
            Self::SearchFiles => Some("Search text"),
            Self::WriteFile => Some("File content"),
            _ => None,
        }
    }
}

impl std::fmt::Display for Operation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ListFiles => "List files",
            Self::ReadFile => "Read file",
            Self::SearchFiles => "Search files",
            Self::WriteFile => "Write file",
            Self::GitStatus => "Git status",
            Self::GitDiff => "Git diff",
        })
    }
}

#[derive(Debug, Clone)]
pub enum Action {
    New,
    Open(i64),
    Name(String),
    Operation(Operation),
    Path(String),
    Value(String),
    AddStep,
    RemoveStep(usize),
    Save,
    Calendar(String),
    Schedule(bool),
    Run,
    Stop,
    Refresh,
    Acknowledge,
    Finished(Result<String, String>),
}

#[derive(Default)]
pub(super) struct Settings {
    entries: Vec<(i64, String)>,
    selected: Option<i64>,
    workspace: PathBuf,
    executor: Operation,
    name: String,
    path: String,
    value: String,
    steps: Vec<Step>,
    editable: bool,
    dirty: bool,
    calendar: String,
    schedule: Schedule,
    run: Option<LastRun>,
    pending: bool,
    pub(super) cancel: Option<watch::Sender<bool>>,
    status: String,
}

impl Settings {
    fn new_draft(&mut self, workspace: PathBuf) {
        self.executor = Operation::default();
        self.selected = None;
        self.workspace = workspace;
        self.name.clear();
        self.path.clear();
        self.value.clear();
        self.steps.clear();
        self.editable = true;
        self.dirty = false;
        self.calendar.clear();
        self.schedule = Schedule::default();
        self.run = None;
        self.status.clear();
    }

    fn can_edit(&self) -> bool {
        self.editable && !self.pending && !self.schedule.enabled
    }

    fn can_run(&self) -> bool {
        self.editable && !self.pending && !self.dirty && self.selected.is_some()
    }

    pub(super) fn pending(&self) -> bool {
        self.pending
    }

    fn add_step(&mut self) -> Result<(), String> {
        let path = self.path.trim();
        let operation = self.executor;
        if operation.uses_path()
            && (path.is_empty()
                && !matches!(operation, Operation::ListFiles | Operation::SearchFiles)
                || std::path::Path::new(path).components().any(|part| {
                    matches!(
                        part,
                        std::path::Component::RootDir | std::path::Component::ParentDir
                    )
                }))
        {
            return Err("Enter a path relative to the workspace.".into());
        }
        let path = if path.is_empty() { "." } else { path };
        let arguments = match operation {
            Operation::ListFiles | Operation::ReadFile => json!({"path": path}),
            Operation::SearchFiles if self.value.trim().is_empty() => {
                return Err("Enter search text.".into());
            }
            Operation::SearchFiles => json!({"path": path, "query": self.value}),
            Operation::WriteFile => json!({"path": path, "content": self.value}),
            Operation::GitDiff | Operation::GitStatus => json!({}),
        };
        let id = (1..=32)
            .map(|i| format!("step-{i}"))
            .find(|id| self.steps.iter().all(|step| step.id != *id))
            .ok_or("A workflow can have up to 32 steps.")?;
        self.steps.push(Step {
            id,
            after: vec![],
            tool: Call {
                name: operation.tool().into(),
                arguments,
            },
        });
        self.path.clear();
        self.value.clear();
        self.dirty = true;
        Ok(())
    }
}

impl App {
    pub(super) fn load_automations(&mut self) {
        if self.automation.pending {
            return;
        }
        if self.automation.workspace.as_os_str().is_empty() {
            self.automation.new_draft(self.workspace.clone());
        }
        if let Err(error) = self.refresh_automations() {
            self.automation.status = error.to_string();
        }
    }

    fn refresh_automations(&mut self) -> qyroq_core::Result<()> {
        self.store.recover()?;
        self.automation.entries = self.store.workflows()?;
        self.agents = self.store.sessions()?;
        if let Some(id) = self.automation.selected {
            self.automation.schedule = self.store.workflow_schedule(id)?;
            self.automation.run = self.store.workflow_last_run(id)?;
        }
        Ok(())
    }

    fn open_automation(&mut self, id: i64) -> qyroq_core::Result<()> {
        let (workflow, _) = self.store.workflow(id)?;
        self.automation.new_draft(workflow.workspace);
        self.automation.editable = workflow.mcp.is_empty()
            && workflow.lsp.is_empty()
            && workflow.steps.iter().all(|step| {
                step.after.is_empty() && Operation::ALL.iter().any(|op| op.tool() == step.tool.name)
            });
        self.automation.selected = Some(id);
        self.automation.name = workflow.name;
        self.automation.steps = workflow.steps;
        self.automation.calendar = self.store.workflow_schedule(id)?.calendar;
        self.refresh_automations()
    }

    pub(super) fn update_automation(&mut self, action: Action) -> Task<Message> {
        let settings = &mut self.automation;
        let result: qyroq_core::Result<()> = match action {
            Action::New if !settings.pending => {
                settings.new_draft(self.workspace.clone());
                Ok(())
            }
            Action::Open(id) if !settings.pending => self.open_automation(id),
            Action::Name(name) if settings.can_edit() => {
                settings.name = name;
                settings.dirty = true;
                Ok(())
            }
            Action::Operation(operation) if settings.can_edit() => {
                settings.executor = operation;
                settings.value.clear();
                Ok(())
            }
            Action::Path(path) if settings.can_edit() => {
                settings.path = path;
                Ok(())
            }
            Action::Value(value) if settings.can_edit() => {
                settings.value = value;
                Ok(())
            }
            Action::AddStep if settings.can_edit() => settings.add_step().map_err(Into::into),
            Action::RemoveStep(index) if settings.can_edit() && index < settings.steps.len() => {
                settings.steps.remove(index);
                settings.dirty = true;
                Ok(())
            }
            Action::Save if settings.can_edit() && !settings.steps.is_empty() => {
                let workflow = Workflow {
                    name: settings.name.trim().to_owned(),
                    workspace: settings.workspace.clone(),
                    steps: settings.steps.clone(),
                    mcp: vec![],
                    lsp: vec![],
                };
                let saved = if let Some(id) = settings.selected {
                    self.store.update_workflow(id, &workflow).map(|()| id)
                } else {
                    self.store.save_workflow(&workflow, true)
                };
                saved.and_then(|id| {
                    self.open_automation(id)?;
                    self.automation.status = "Workflow saved.".into();
                    Ok(())
                })
            }
            Action::Calendar(value) if settings.can_run() && !settings.schedule.enabled => {
                settings.calendar = value;
                Ok(())
            }
            Action::Schedule(enabled) if !settings.pending => {
                if let Some(id) = settings.selected
                    && (!enabled || settings.can_run())
                    && enabled != settings.schedule.enabled
                {
                    let database = self.database.clone();
                    let calendar = settings.calendar.trim().to_owned();
                    settings.pending = true;
                    settings.status = "Updating schedule…".into();
                    return Task::perform(
                        async move {
                            let executable =
                                std::env::current_exe().map_err(|error| error.to_string())?;
                            automation::schedule(&database, id, &calendar, enabled, &executable)
                                .await
                                .map_err(|error| error.to_string())?;
                            Ok(if enabled {
                                "Schedule enabled."
                            } else {
                                "Schedule disabled."
                            }
                            .into())
                        },
                        |result| Message::Automation(Action::Finished(result)),
                    );
                }
                Ok(())
            }
            Action::Run
                if settings.can_run() && self.tasks.is_empty() && !self.restoring_checkpoint =>
            {
                if let Some(id) = settings.selected {
                    let database = self.database.clone();
                    let (events, _) = mpsc::channel();
                    let (stop, cancel) = watch::channel(false);
                    settings.pending = true;
                    settings.cancel = Some(stop);
                    settings.status = "Running…".into();
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || -> qyroq_core::Result<String> {
                                let runtime = tokio::runtime::Builder::new_current_thread()
                                    .enable_all()
                                    .build()?;
                                runtime
                                    .block_on(automation::run_cancel(&database, id, events, cancel))
                                    .map(|reply| reply.content)
                            })
                            .await
                            .map_err(|error| error.to_string())?
                            .map_err(|error| error.to_string())
                        },
                        |result| Message::Automation(Action::Finished(result)),
                    );
                }
                Ok(())
            }
            Action::Stop => {
                if let Some(cancel) = &settings.cancel {
                    let _ = cancel.send(true);
                }
                Ok(())
            }
            Action::Refresh if !settings.pending => self.refresh_automations(),
            Action::Acknowledge if !settings.pending => {
                if let Some(id) = settings.selected {
                    self.store
                        .acknowledge_workflow(id)
                        .and_then(|()| self.refresh_automations())
                } else {
                    Ok(())
                }
            }
            Action::Finished(result) => {
                settings.pending = false;
                settings.cancel = None;
                settings.status = result.unwrap_or_else(|error| error);
                if self.closing {
                    return self.close();
                }
                self.refresh_automations()
            }
            _ => Ok(()),
        };
        if let Err(error) = result {
            self.automation.status = error.to_string();
        }
        Task::none()
    }

    pub(super) fn automation_settings(&self) -> Element<'_, Message> {
        let settings = &self.automation;
        let edit = settings.can_edit();
        let run = settings.can_run() && self.tasks.is_empty() && !self.restoring_checkpoint;
        let msg = Message::Automation;
        let control = |label, action, enabled: bool| {
            button(label)
                .style(theme::outlined)
                .on_press_maybe(enabled.then_some(msg(action)))
        };
        let mut saved = column![control("New workflow", Action::New, !settings.pending)].spacing(8);
        for (id, name) in &settings.entries {
            saved = saved.push(
                button(text(name))
                    .width(Length::Fill)
                    .style(if settings.selected == Some(*id) {
                        theme::selected
                    } else {
                        theme::quiet
                    })
                    .on_press_maybe((!settings.pending).then_some(msg(Action::Open(*id)))),
            );
        }
        let mut steps = column![].spacing(7);
        for (index, step) in settings.steps.iter().enumerate() {
            let title = Operation::ALL
                .iter()
                .find(|op| op.tool() == step.tool.name)
                .map(ToString::to_string)
                .unwrap_or_else(|| step.tool.name.clone());
            let path = step.tool.arguments["path"].as_str().unwrap_or_default();
            steps = steps.push(
                row![
                    text(if path.is_empty() {
                        title
                    } else {
                        format!("{title} · {path}")
                    })
                    .width(Length::Fill),
                    control("Remove", Action::RemoveStep(index), edit),
                ]
                .spacing(8),
            );
        }
        let name = text_input("Workflow name", &settings.name).style(theme::input);
        let mut form = column![
            text(settings.workspace.display().to_string()).size(12),
            if edit {
                name.on_input(move |name| msg(Action::Name(name)))
            } else {
                name
            },
            steps
        ]
        .spacing(10);
        if edit {
            let mut entry = row![
                pick_list(Operation::ALL, Some(settings.executor), move |op| msg(
                    Action::Operation(op)
                ))
                .style(theme::pick_list_style)
            ]
            .spacing(8);
            if settings.executor.uses_path() {
                entry = entry.push(
                    text_input("Relative path", &settings.path)
                        .style(theme::input)
                        .on_input(move |path| msg(Action::Path(path))),
                );
            }
            entry = entry.push(control(
                "Add step",
                Action::AddStep,
                settings.steps.len() < 32,
            ));
            form = form.push(entry);
            if let Some(label) = settings.executor.extra() {
                form = form.push(
                    text_input(label, &settings.value)
                        .style(theme::input)
                        .on_input(move |value| msg(Action::Value(value))),
                );
            }
            form = form.push(control(
                "Save workflow",
                Action::Save,
                !settings.name.trim().is_empty() && !settings.steps.is_empty(),
            ));
        }

        if settings.selected.is_some() {
            let calendar =
                text_input("daily or Mon..Fri 09:00", &settings.calendar).style(theme::input);
            form = form
                .push(text("Schedule").size(16))
                .push(
                    row![
                        if settings.can_run() && !settings.schedule.enabled {
                            calendar.on_input(move |value| msg(Action::Calendar(value)))
                        } else {
                            calendar
                        },
                        if settings.schedule.enabled {
                            control("Disable", Action::Schedule(false), !settings.pending)
                        } else {
                            control(
                                "Enable",
                                Action::Schedule(true),
                                settings.can_run() && !settings.calendar.trim().is_empty(),
                            )
                        },
                    ]
                    .spacing(8),
                )
                .push(
                    row![
                        control("Run now", Action::Run, run),
                        control("Refresh", Action::Refresh, !settings.pending),
                        Space::new().width(Length::Fill),
                    ]
                    .spacing(8),
                );
            if settings.cancel.is_some() {
                form = form.push(control("Stop", Action::Stop, true));
            }
            if let Some(last) = &settings.run {
                form = form.push(text(format!("Last run · {}", last.state)).size(16));
                if !last.detail.is_empty() {
                    form = form.push(text(&last.detail).size(12));
                }
                for entry in &last.actions {
                    form = form.push(text(entry).font(iced::Font::MONOSPACE).size(12));
                }
                if last.needs_review {
                    form = form.push(control(
                        "Mark reviewed",
                        Action::Acknowledge,
                        !settings.pending,
                    ));
                }
            }
        }
        if !settings.status.is_empty() {
            form = form.push(text(&settings.status).size(12));
        }
        row![saved.width(158), form.width(Length::Fill)]
            .spacing(22)
            .into()
    }
}
