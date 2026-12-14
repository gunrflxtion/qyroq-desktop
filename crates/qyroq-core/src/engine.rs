use crate::{
    Message, Result,
    provider::{self, Config, Reply},
};
use tokio::sync::watch;

pub const MAX_CONTEXT_BYTES: usize = 64 * 1024;

pub fn validate_context(messages: &[Message]) -> Result<()> {
    let bytes: usize = messages.iter().map(|m| m.content.len()).sum();
    if bytes > MAX_CONTEXT_BYTES {
        return Err("Context exceeds 64 KiB. Start a new chat to continue.".into());
    }
    if messages
        .last()
        .is_none_or(|m| m.role != "user" || m.content.trim().is_empty())
    {
        return Err("Enter a task goal".into());
    }
    Ok(())
}

pub fn retain_recent_history(messages: &mut Vec<Message>, budget: usize) {
    let mut used: usize = 0;
    let mut start = messages.len();
    for message in messages.iter().rev() {
        if start < messages.len() && used.saturating_add(message.content.len()) > budget {
            break;
        }
        used += message.content.len();
        start -= 1;
    }
    messages.drain(..start);
}

pub async fn run(
    config: Config,
    messages: Vec<Message>,
    mut cancel: watch::Receiver<bool>,
) -> Result<Reply> {
    validate_context(&messages)?;
    if *cancel.borrow() {
        return Err("Task cancelled".into());
    }
    tokio::select! {
        result = provider::complete(config, messages) => result,
        _ = cancel.changed() => Err("Task cancelled. The provider may already have processed the request.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;

    #[test]
    fn recent_history_retains_the_current_turn_in_a_long_session() {
        let mut context: Vec<_> = (0..30)
            .map(|i| Message {
                role: if i % 2 == 0 { "user" } else { "assistant" }.into(),
                content: format!("{i}:{}", "a".repeat(4000)),
            })
            .collect();
        context.push(Message {
            role: "user".into(),
            content: "Continue the current chat".into(),
        });
        assert!(validate_context(&context).is_err());
        retain_recent_history(&mut context, 44 * 1024);
        assert!(validate_context(&context).is_ok());
        assert!(context[0].content.starts_with("19:"));
        assert_eq!(context.last().unwrap().content, "Continue the current chat");
    }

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
        assert!(result.unwrap_err().to_string().contains("cancelled"));
    }
}
