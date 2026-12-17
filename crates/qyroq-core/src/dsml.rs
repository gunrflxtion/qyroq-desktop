//! Strict compatibility for a single desktop invocation. Never extract a call
//! from surrounding prose, nested markup, or a batch.
use serde_json::{Map, Value};

pub(crate) fn detected(text: &str) -> bool {
    text.split('<').skip(1).any(|part| {
        let tag = part.trim_start_matches([' ', '/', '｜', '|']);
        tag.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("DSML"))
    })
}

pub(crate) fn desktop(text: &str) -> Option<Value> {
    for marker in ["｜DSML｜", "|DSML|", " | DSML | ", " ｜ DSML ｜ "] {
        if let Some(body) = text.strip_prefix(&format!("<{marker}calls>")) {
            return parse(body, marker);
        }
    }
    None
}

fn parse(body: &str, marker: &str) -> Option<Value> {
    let body = body.strip_suffix(&format!("</{marker}calls>"))?.trim();
    let body = body
        .strip_prefix(&format!("<{marker}invoke name=\""))?
        .strip_suffix(&format!("</{marker}invoke>"))?;
    let (name, mut rest) = body.split_once("\">")?;
    let keys: &[&str] = match name {
        "desktop.apps" => &["query"],
        "desktop.search" => &["app", "query"],
        "desktop.inspect" => &["app", "window", "query", "offset"],
        "desktop.activate" => &["id", "action", "recipient"],
        "desktop.read" => &["id"],
        _ => return None,
    };
    let mut args = Map::new();
    while !rest.trim().is_empty() {
        let field = rest
            .trim_start()
            .strip_prefix(&format!("<{marker}parameter name=\""))?;
        let (key, field) = field.split_once('"')?;
        if !keys.contains(&key) || args.contains_key(key) {
            return None;
        }
        let field = field
            .strip_prefix(" string=\"true\">")
            .or_else(|| field.strip_prefix(" string=\"false\">"))
            .or_else(|| field.strip_prefix('>'))?;
        let (value, tail) = field.split_once(&format!("</{marker}parameter>"))?;
        if value.contains(['<', '>'])
            || value.trim().is_empty()
            || value.len() > 512
            || value.chars().any(char::is_control)
        {
            return None;
        }
        let value = if matches!(key, "id" | "offset") {
            Value::from(value.parse::<u64>().ok()?)
        } else {
            Value::from(value)
        };
        args.insert(key.into(), value);
        rest = tail;
    }
    match name {
        "desktop.activate" | "desktop.read" if !args.contains_key("id") => return None,
        "desktop.inspect" if !args.contains_key("app") => return None,
        "desktop.search" if !args.contains_key("query") || !args.contains_key("app") => {
            return None;
        }
        _ => {}
    }
    Some(serde_json::json!({"kind":"tool","name":name,"arguments":args}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_single_desktop_call_only() {
        let arg = r#"<｜DSML｜parameter name="id" string="true">17</｜DSML｜parameter>"#;
        let call = format!(
            r#"<｜DSML｜calls><｜DSML｜invoke name="desktop.activate">{arg}</｜DSML｜invoke></｜DSML｜calls>"#
        );
        for marker in ["｜DSML｜", "|DSML|", " | DSML | "] {
            let raw = call.replace("｜DSML｜", marker);
            assert!(detected(&raw));
            assert_eq!(desktop(&raw).unwrap()["arguments"]["id"], 17);
        }
        for invalid in [
            format!("example {call}"),
            call.repeat(2),
            call.replace(arg, &arg.repeat(2)),
            call.replace("17", "invalid"),
            call.replace("desktop.activate", "terminal.run"),
            call.replace("17", "<nested>"),
        ] {
            assert!(detected(&invalid));
            assert!(desktop(&invalid).is_none());
        }
    }
}
