use super::*;
use serde_json::{Value, json};

#[derive(Default)]
pub(crate) struct Policy {
    pub started: bool,
    pub shared: bool,
    uses: std::collections::HashMap<&'static str, u8>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Tier {
    Routine,
    Class(&'static str),
    Blocked,
}

pub(super) fn classify(call: &Call, target: &Value, outside: bool) -> Tier {
    use Tier::*;
    if outside {
        return Blocked;
    }
    let label = target["element"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    match call.name.as_str() {
        "desktop.inspect" | "desktop.read" | "desktop.scan" | "desktop.open" | "desktop.close"
        | "desktop.type" | "desktop.input" | "desktop.search" | "desktop.calculate"
        | "browser.fields" | "browser.wait" | "browser.text" | "browser.navigate"
        | "browser.type" => Routine,
        "terminal.run" => Class("sandboxed commands"),
        "desktop.saved" | "desktop.press" => Class("send"),
        "desktop.key"
            if matches!(
                call.arguments["key"].as_str(),
                Some("Tab" | "Escape" | "BackSpace" | "Left" | "Right" | "Up" | "Down")
            ) =>
        {
            Routine
        }
        "desktop.activate" | "browser.click"
            if target.get("draft").is_some()
                || matches!(label.as_str(), "post" | "publish" | "posting" | "unggah") =>
        {
            Class("post")
        }
        "desktop.activate" | "browser.click"
            if matches!(
                label.as_str(),
                "send" | "kirim" | "send message" | "kirim pesan"
            ) =>
        {
            Class("send")
        }
        "desktop.activate" | "browser.click"
            if matches!(
                label.as_str(),
                "next" | "lanjut" | "cancel" | "batal" | "close" | "tutup" | "back" | "kembali"
            ) =>
        {
            Routine
        }
        "file.write" | "file.patch" | "report.pdf" => Class("workspace edits"),
        _ => Blocked,
    }
}

impl Policy {
    fn allow(&mut self, tier: Tier) -> bool {
        match tier {
            Tier::Routine => true,
            Tier::Class(key) => self.uses.get_mut(key).is_some_and(|count| {
                if *count >= 3 {
                    return false;
                }
                *count += 1;
                true
            }),
            Tier::Blocked => false,
        }
    }

    pub(super) fn authorize(&mut self, call: &Call, target: &Value, outside: bool) -> bool {
        if self.shared {
            return matches!(call.name.as_str(), "browser.text" | "browser.network");
        }
        self.started && self.allow(classify(call, target, outside))
    }
}

pub(super) async fn start(
    context: &mut Context,
    events: &Sender<Event>,
    goal: &str,
    mode: AccessMode,
) -> Result<()> {
    let mut classes = vec![];
    if mode != AccessMode::ReadOnly {
        classes.push("workspace edits");
        classes.push("sandboxed commands");
        let request = goal.trim_start().to_lowercase();
        if ["send ", "kirim ", "kirimkan "]
            .iter()
            .any(|s| request.starts_with(s))
        {
            classes.push("send");
        }
        if ["post ", "publish ", "unggah ", "posting "]
            .iter()
            .any(|s| request.starts_with(s))
        {
            classes.push("post");
        }
    }
    let details = json!({
        "task_scope":"Only approval for this task. Allow reads and screen observations sent to the model, routine application and browser controls within the selected access mode, and up to three actions per listed class. No further prompts.",
        "task":goal,"workspace":context.workspace,"mode":mode.to_string(),"classes":classes
    });
    let id = context
        .store
        .action_begin(context.run, "task.start", &json!({"classes":classes}))?;
    let (response, receiver) = oneshot::channel();
    events
        .send(Event::Permission {
            id,
            tool: "task.start".into(),
            arguments: details,
            rememberable: false,
            response,
        })
        .map_err(|_| "Approval interface unavailable")?;
    if !matches!(receiver.await, Ok(Approval::Allow | Approval::Always)) {
        context.store.action_state(id, "denied", "Task declined")?;
        return Err("Task declined. No model request or action was run.".into());
    }
    context
        .store
        .action_state(id, "completed", "Task permissions granted")?;
    context.policy.started = true;
    context.policy.uses = classes.into_iter().map(|key| (key, 0)).collect();
    Ok(())
}

pub(super) async fn verify(
    context: &mut Context,
    events: &Sender<Event>,
    call: &Call,
    expect: &str,
    output: &mut String,
) -> Result<()> {
    use crate::plan::{Verdict, assess};
    if !crate::plan::valid_expect(expect) {
        return Err("Missing or invalid planned evidence.".into());
    }
    let mut uncertain = 0;
    let mut contradicted = false;
    loop {
        match assess(&call.name, output, expect) {
            Verdict::Pass => return Ok(()),
            Verdict::Fail if contradicted => {
                return Err(
                    "The observation contradicts the plan after one retry. Task stopped.".into(),
                );
            }
            Verdict::Fail => contradicted = true,
            Verdict::Uncertain if contradicted => {
                return Err("The contradiction was not resolved on retry. Task stopped.".into());
            }
            Verdict::Uncertain if uncertain == 3 => {
                return Err(
                    "The planned result remains unverified after three additional observations."
                        .into(),
                );
            }
            Verdict::Uncertain => uncertain += 1,
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        *output = perform(context, call, true, false, events).await?;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn class_grants_are_separate_and_expire() {
        let mut p = Policy::default();
        let send = Tier::Class("send");
        assert!(!p.allow(send));
        p.uses.insert("send", 0);
        assert!(!p.allow(Tier::Class("post")));
        for _ in 0..3 {
            assert!(p.allow(send));
        }
        assert!(!p.allow(send));
        assert!(!Policy::default().allow(send));
    }
    #[test]
    fn only_observed_safe_labels_skip_review() {
        let call = Call {
            name: "desktop.activate".into(),
            arguments: json!({"label":"Next"}),
        };
        for label in ["Next", "lanjut", "Batal", "Tutup"] {
            assert_eq!(
                classify(&call, &json!({"element":label}), false),
                Tier::Routine
            )
        }
        assert_eq!(
            classify(&call, &json!({"element":"Transfer"}), false),
            Tier::Blocked
        );
        assert_eq!(
            classify(&call, &json!({"element":"Send"}), false),
            Tier::Class("send")
        );
    }

    #[tokio::test]
    async fn observations_and_exhausted_grants_never_request_permission() {
        let root = std::env::temp_dir().join(format!(
            "qyroq-gate-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let db = root.join("test.db");
        let store = Store::open(&db).unwrap();
        let run = store
            .begin_run(store.create_session().unwrap(), "check")
            .unwrap();
        let mut ctx = Context::new(&root, &db, run, vec![], vec![]).unwrap();
        ctx.desktop_browser = true;
        ctx.coordinated = true;
        ctx.policy.started = true;
        ctx.policy.uses.insert("workspace edits", 3);
        let (tx, rx) = std::sync::mpsc::channel();
        let read = Call {
            name: "file.read".into(),
            arguments: json!({"path":"result"}),
        };
        let write = Call {
            name: "file.write".into(),
            arguments: json!({"path":"result","content":"blocked"}),
        };
        let check = async {
            let mut observation = "queued".to_string();
            std::fs::write(root.join("result"), "queued").unwrap();
            let before = store.action_count(run).unwrap();
            assert!(
                verify(&mut ctx, &tx, &read, "sent", &mut observation)
                    .await
                    .is_err()
            );
            assert_eq!(store.action_count(run).unwrap() - before, 3);
            observation = "not sent".to_string();
            std::fs::write(root.join("result"), "not sent").unwrap();
            let before = store.action_count(run).unwrap();
            assert!(
                verify(&mut ctx, &tx, &read, "sent", &mut observation)
                    .await
                    .is_err()
            );
            assert_eq!(store.action_count(run).unwrap() - before, 1);
            assert!(
                perform(&mut ctx, &write, true, false, &tx)
                    .await
                    .unwrap()
                    .starts_with("TOOL FAILED:")
            );
            assert_eq!(
                std::fs::read_to_string(root.join("result")).unwrap(),
                "not sent"
            );
            let denied = store
                .action_begin(run, &write.name, &write.arguments)
                .unwrap();
            store
                .action_state(denied, "denied", "user declined")
                .unwrap();
            ctx.policy.uses.insert("workspace edits", 0);
            assert!(perform(&mut ctx, &write, true, true, &tx).await.is_err());
        };
        tokio::time::timeout(Duration::from_secs(6), check)
            .await
            .unwrap();
        assert!(!rx.try_iter().any(|e| matches!(e, Event::Permission { .. })));
        std::fs::remove_dir_all(root).unwrap();
    }
}
