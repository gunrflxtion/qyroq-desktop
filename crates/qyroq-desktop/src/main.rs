#![cfg_attr(windows, windows_subsystem = "windows")]
mod executor;
mod frame;
mod icons;
mod layout;
mod popover;
mod theme;
mod ui;
mod vibrancy;

struct RendererLog;
impl log::Log for RendererLog {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.target().starts_with("iced_wgpu::window")
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            let message = record.args().to_string();
            if message.starts_with("Selected:") {
                eprintln!("qyroq-renderer={message}");
            }
        }
    }
    fn flush(&self) {}
}
fn main() -> std::process::ExitCode {
    if std::env::args().nth(1).as_deref() == Some(qyroq_core::shared_tab::ORIGIN) {
        return match qyroq_core::shared_tab::host() {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(_) => std::process::ExitCode::FAILURE,
        };
    }
    if std::env::var_os("QYROQ_RENDERER_INFO").is_some() {
        let _ = log::set_logger(&RendererLog);
        log::set_max_level(log::LevelFilter::Info);
    }
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
    if arguments
        .first()
        .is_some_and(|arg| arg == "--watch-workflow")
    {
        let result = match (
            arguments.get(1).and_then(|id| id.parse().ok()),
            arguments.get(2),
        ) {
            (Some(id), Some(path)) => qyroq_core::automation::watch_file(id, path),
            _ => Err("Usage: qyroq --watch-workflow ID RELATIVE_FILE".into()),
        };
        return match result {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    if let Some(mode @ ("--run-workflow" | "--run-scheduled-workflow")) =
        arguments.first().map(String::as_str)
    {
        let result = arguments
            .get(1)
            .ok_or("Missing workflow ID")
            .and_then(|s| s.parse::<i64>().map_err(|_| "Invalid workflow ID"))
            .map_err(|e| -> qyroq_core::Error { e.into() })
            .and_then(if mode == "--run-scheduled-workflow" {
                qyroq_core::automation::headless_scheduled
            } else {
                qyroq_core::automation::headless
            });
        return match result {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    #[cfg(target_os = "linux")]
    let prefer_vulkan = std::env::var_os("WGPU_BACKEND").is_none();
    #[cfg(target_os = "linux")]
    if prefer_vulkan {
        // No other threads have been started before creating the UI.
        unsafe { std::env::set_var("WGPU_BACKEND", "vulkan") };
    }
    match ui::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            #[cfg(target_os = "linux")]
            if prefer_vulkan
                && matches!(
                    e.downcast_ref::<iced::Error>(),
                    Some(iced::Error::GraphicsCreationFailed(_))
                )
                && let Ok(exe) = std::env::current_exe()
            {
                use std::os::unix::process::CommandExt;
                eprintln!("Qyroq: Vulkan failed. Retrying with OpenGL.");
                let error = std::process::Command::new(exe)
                    .args(&arguments)
                    .env("WGPU_BACKEND", "gl")
                    .exec();
                eprintln!("Qyroq: {error}");
            }
            eprintln!("Qyroq: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
