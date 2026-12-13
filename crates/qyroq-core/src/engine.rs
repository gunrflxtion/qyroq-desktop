use crate::{
    Message, Result,
    provider::{self, Config, Reply},
};
use tokio::sync::watch;

pub const MAX_CONTEXT_BYTES: usize = 64 * 1024;

pub fn validate_context(messages: &[Message]) -> Result<()> {
    let bytes: usize = messages.iter().map(|m| m.content.len()).sum();
    if bytes > MAX_CONTEXT_BYTES {
        return Err("Konteks melebihi 64 KiB. Buat sesi baru sebelum melanjutkan.".into());
    }
    if messages
        .last()
        .is_none_or(|m| m.role != "user" || m.content.trim().is_empty())
    {
        return Err("Tujuan tugas belum diisi".into());
    }
    Ok(())
}

pub async fn run(
    config: Config,
    messages: Vec<Message>,
    mut cancel: watch::Receiver<bool>,
) -> Result<Reply> {
    validate_context(&messages)?;
    if *cancel.borrow() {
        return Err("Tugas dibatalkan".into());
    }
    tokio::select! {
        result = provider::complete(config, messages) => result,
        _ = cancel.changed() => Err("Tugas dibatalkan; penyedia mungkin sudah memproses permintaan".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;

    #[test]
    fn budget_rejects_oversized_context() {
        assert!(
            validate_context(&[Message {
                role: "user".into(),
                content: "x".repeat(MAX_CONTEXT_BYTES + 1)
            }])
            .is_err()
        );
        assert!(validate_context(&[]).is_err());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn cancelled_task_never_contacts_provider() {
        let (_, cancel) = watch::channel(true);
        let config = Config {
            provider: Provider::Ollama,
            endpoint: "http://127.0.0.1:1".into(),
            model: "unused".into(),
            output_limit: 32,
        };
        let result = run(
            config,
            vec![Message {
                role: "user".into(),
                content: "stop".into(),
            }],
            cancel,
        )
        .await;
        assert!(result.unwrap_err().to_string().contains("dibatalkan"));
    }
}
