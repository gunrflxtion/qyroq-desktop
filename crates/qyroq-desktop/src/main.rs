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
    if std::env::var_os("QYROQ_RENDERER_INFO").is_some() {
        let _ = log::set_logger(&RendererLog);
        log::set_max_level(log::LevelFilter::Info);
    }
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
    if arguments.first().is_some_and(|s| s == "--run-workflow") {
        let result = arguments
            .get(1)
            .ok_or("Missing workflow ID")
            .and_then(|s| s.parse::<i64>().map_err(|_| "Invalid workflow ID"))
            .map_err(|e| -> qyroq_core::Error { e.into() })
            .and_then(qyroq_core::automation::headless);
        return match result {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    match ui::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Qyroq: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
