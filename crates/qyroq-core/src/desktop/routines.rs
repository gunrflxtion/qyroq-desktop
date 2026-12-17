use super::*;

pub(crate) fn request(prompt: &str) -> Option<Call> {
    let prompt = prompt.trim();
    let lower = prompt.to_ascii_lowercase();
    for prefix in [
        "kirimkan chat ke telegram ke saved messages dengan ",
        "kirim pesan ke saved messages telegram ",
        "kirim ke saved messages telegram ",
        "send to telegram saved messages ",
    ] {
        if lower.starts_with(prefix) {
            let text = prompt[prefix.len()..].trim();
            if text.is_empty() || text.len() > 4096 || text.chars().any(char::is_control) {
                return None;
            }
            return Some(Call {
                name: "desktop.saved".into(),
                arguments: json!({"app":"Telegram","recipient":"Saved Messages","text":text}),
            });
        }
    }
    let expression = [
        "buka aplikasi kalkulator dan ketik ",
        "buka kalkulator dan ketik ",
        "buka kalkulator lalu ketik ",
        "open calculator and type ",
    ]
    .iter()
    .find_map(|p| lower.strip_prefix(p))?;
    let (expr, answer) = addition(expression)?;
    Some(Call {
        name: "desktop.calculate".into(),
        arguments: json!({"app":"Calculator","expression":expr,"result":answer}),
    })
}

pub(super) fn addition(expr: &str) -> Option<(String, i64)> {
    let (a, b) = expr.split_once('+')?;
    let a = a.trim().parse::<i32>().ok()?;
    let b = b.trim().parse::<i32>().ok()?;
    Some((format!("{a}+{b}"), i64::from(a) + i64::from(b)))
}

pub(super) fn message_field(name: &str) -> bool {
    matches!(
        name.trim()
            .trim_end_matches(['.', '…'])
            .to_lowercase()
            .as_str(),
        "write a message" | "type a message" | "tulis pesan" | "ketik pesan" | "message" | "pesan"
    )
}

fn saved_title(title: &str) -> bool {
    let title = title.split(" @ ").next().unwrap_or("").trim();
    matches!(
        title,
        "Saved Messages"
            | "Pesan Tersimpan"
            | "Saved Messages - Telegram"
            | "Pesan Tersimpan - Telegram"
    )
}

pub(super) async fn editable(bus: &Connection, target: &Target, states: &[u32]) -> bool {
    if state(states, EDITABLE_STATE) {
        return true;
    }
    if !app_matches("Telegram", &target.app)
        || !matches!(target.role.as_str(), "text" | "entry" | "paragraph")
    {
        return false;
    }
    let Ok(accessible) = proxy(bus, &target.object, ACCESSIBLE).await else {
        return false;
    };
    let interfaces: zbus::Result<Vec<String>> = accessible.call("GetInterfaces", &()).await;
    interfaces.is_ok_and(|list| list.iter().any(|i| i == EDITABLE))
}

impl Desktop {
    pub(super) async fn saved_target(&mut self) -> Result<Value> {
        let bus = self.connection().await?;
        let inspect = Call {
            name: "desktop.inspect".into(),
            arguments: json!({"app":"Telegram","composer_only":true}),
        };
        self.inspect(&bus, &inspect).await?;
        let mut fields = Vec::new();
        for (id, t) in &self.nodes {
            if !saved_title(&t.window_name)
                || !matches!(t.role.as_str(), "text" | "entry" | "paragraph")
            {
                continue;
            }
            let (_, _, states) = details(&bus, &t.object).await?;
            if (state(&states, FOCUSED) || message_field(&t.name))
                && editable(&bus, t, &states).await
                && !["search", "cari", "filter"]
                    .iter()
                    .any(|s| t.name.to_lowercase().contains(s))
            {
                fields.push((*id, t));
            }
        }
        let [(id, t)] = fields.as_slice() else {
            return Err("Open Saved Messages in Telegram Desktop and focus the empty message field. No message was sent.".into());
        };
        let input = proxy(&bus, &t.object, TEXT).await?;
        let count: i32 = input.get_property("CharacterCount").await?;
        if count != 0 {
            return Err(
                "The Telegram message field contains a draft. It was left unchanged.".into(),
            );
        }
        self.saved_id = Some(*id);
        Ok(
            json!({"window":t.window_name,"recipient":"Saved Messages","field":t.object.1.as_str(),"application":t.object.0}),
        )
    }

    pub(super) async fn send_saved(&mut self, call: &Call) -> Result<String> {
        let id = self.saved_id.take().ok_or("No approved composer")?;
        let text = field(call, "text")?;
        let t = self.nodes.get(&id).ok_or("Telegram target expired")?;
        let bus = self.bus.clone().ok_or("Missing accessibility bus")?;
        let (title, _, _) = details(&bus, &t.window).await?;
        let (_, _, states) = details(&bus, &t.object).await?;
        let input = proxy(&bus, &t.object, TEXT).await?;
        let count: i32 = input.get_property("CharacterCount").await?;
        if title != t.window_name
            || !saved_title(&title)
            || !(state(&states, FOCUSED) || message_field(&t.name))
            || count != 0
        {
            return Err(TargetChanged.into());
        }
        let object = t.object.clone();
        drop(input);
        Box::pin(self.execute(&Call {
            name: "desktop.type".into(),
            arguments: json!({"id":id,"text":text}),
        }))
        .await?;
        Box::pin(self.execute(&Call {
            name: "desktop.press".into(),
            arguments: json!({"id":id,"key":"Enter","recipient":"Saved Messages"}),
        }))
        .await?;
        let input = proxy(&bus, &object, TEXT).await?;
        for _ in 0..8 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let n: i32 = input.get_property("CharacterCount").await?;
            if n == 0 {
                return Ok("Enter was pressed in Saved Messages and the message field is empty. Server delivery is unconfirmed.".into());
            }
        }
        Err("Enter was already pressed. Check Telegram before retrying.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dispatch() {
        assert_eq!(
            request("buka aplikasi kalkulator dan ketik 1+1")
                .unwrap()
                .arguments["result"],
            2
        );
        assert!(request("buka kalkulator dan ketik 1+1 lalu hapus").is_none());
        assert_eq!(
            request("kirimkan chat ke telegram ke saved messages dengan Hallo")
                .unwrap()
                .arguments["text"],
            "Hallo"
        );
        assert!(request("kirimkan chat ke telegram ke Rina dengan Hallo").is_none());
        assert!(saved_title("Saved Messages @ G (591)"));
        assert!(!saved_title("Other - Saved Messages"));
    }
}
