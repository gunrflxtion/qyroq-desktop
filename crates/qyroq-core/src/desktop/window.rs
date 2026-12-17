use super::*;
use crate::provider::vision::{ImageInput, MAX_IMAGE_BYTES};
use tokio::io::AsyncWriteExt;

fn matches_text(words: &[Value], expected: &str) -> bool {
    let normalize = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    let actual = words
        .iter()
        .filter_map(|v| v[2].as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let phrase = normalize(expected);
    !phrase.is_empty() && format!(" {} ", normalize(&actual)).contains(&format!(" {phrase} "))
}

use tokio::{io::AsyncReadExt, process::Command};

async fn xdo(args: &[&str]) -> Result<String> {
    let mut command = Command::new("xdotool");
    command.args(args).env_remove("QYROQ_API_KEY");
    let output = crate::sandbox::capture(command, 4)
        .await
        .map_err(|e| format!("X11 xdotool: {e}"))?;
    if !output.status.success() {
        return Err(
            "X11 action failed. Check the exact visible window title and xdotool installation."
                .into(),
        );
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

pub(super) async fn refreshed_scan(call: &Call, id: u64, pid: u64) -> Result<Value> {
    let id = id.to_string();
    let title = xdo(&["getwindowname", &id]).await?;
    let mut fresh = call.clone();
    fresh.arguments["window"] = Value::String(title);
    let found = target(&fresh).await?;
    if found["id"] != id || found["pid"] != pid {
        return Err("Window identity changed. Inspect again.".into());
    }
    Ok(found)
}

pub(super) async fn target(call: &Call) -> Result<Value> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_none() {
        return Err(
            "Window input requires an X11 session. Use desktop.inspect for accessible controls."
                .into(),
        );
    }
    let title = field(call, "window")?;
    if title.trim().is_empty() || title.len() > 256 || title.chars().any(char::is_control) {
        return Err("Specify one exact window title".into());
    }
    let mut pattern = String::from("^");
    for ch in title.chars() {
        if r"\.^$|?*+()[]{}".contains(ch) {
            pattern.push('\\');
        }
        pattern.push(ch);
    }
    pattern.push('$');
    let id = match xdo(&["search", "--onlyvisible", "--name", &pattern]).await {
        Ok(id) => id,
        Err(_) => {
            // BUG-07: a title miss used to fail with the generic xdotool
            // error, so the agent could not tell a wrong guess from a
            // missing tool. List the visible titles so it can correct
            // the guess from desktop.apps.
            let visible = visible_titles().await.unwrap_or_default();
            let list = if visible.is_empty() {
                "none".to_owned()
            } else {
                visible.join(", ")
            };
            return Err(format!(
                "No visible window titled {title:?}. Visible windows: {list}. Use the exact title from desktop.apps."
            )
            .into());
        }
    };
    if id.parse::<u32>().is_err() || xdo(&["getwindowname", &id]).await? != title {
        return Err("Choose a unique visible window".into());
    }
    let pid = xdo(&["getwindowpid", &id]).await?.parse::<u32>()?;
    if pid == std::process::id() {
        return Err("Choose another application".into());
    }
    let geometry = xdo(&["getwindowgeometry", "--shell", &id]).await?;
    let dimension = |key: &str| {
        geometry
            .lines()
            .find_map(|line| line.strip_prefix(key)?.parse::<u64>().ok())
    };
    let width = dimension("WIDTH=").ok_or("Missing width")?;
    let height = dimension("HEIGHT=").ok_or("Missing height")?;
    if width == 0 || height == 0 || width.saturating_mul(height) > 10_000_000 {
        return Err("Resize the window before scanning".into());
    }
    validate_input(call, width, height)?;
    Ok(json!({"window":title,"id":id,"pid":pid,"width":width,"height":height}))
}

async fn visible_titles() -> Result<Vec<String>> {
    let ids = xdo(&["search", "--onlyvisible", "--name", ".*"]).await?;
    let mut titles = vec![];
    for id in ids.lines().take(10) {
        if let Ok(name) = xdo(&["getwindowname", id]).await
            && !name.trim().is_empty()
        {
            titles.push(name);
        }
    }
    Ok(titles)
}

fn validate_input(call: &Call, width: u64, height: u64) -> Result<()> {
    match call.name.as_str() {
        "desktop.close" => {}
        "desktop.scan" => {
            if call.arguments.get("expect").is_some_and(|v| {
                v.as_str()
                    .is_none_or(|s| s.trim().is_empty() || s.len() > 512)
            }) {
                return Err("Expected text must be 1–512 bytes".into());
            }
        }
        "desktop.click" => {
            if call.arguments["x"].as_u64().is_none_or(|x| x >= width)
                || call.arguments["y"].as_u64().is_none_or(|y| y >= height)
            {
                return Err("Point outside window".into());
            }
        }
        "desktop.key" => {
            let key = field(call, "key")?;
            if !matches!(
                key,
                "Tab"
                    | "Return"
                    | "Escape"
                    | "BackSpace"
                    | "Left"
                    | "Right"
                    | "Up"
                    | "Down"
                    | "space"
            ) {
                return Err("Unsupported navigation key".into());
            }
        }
        "desktop.input" => {
            let text = field(call, "text")?;
            if text.is_empty() || text.len() > 1024 || text.chars().any(char::is_control) {
                return Err("Use one line up to 1024 bytes".into());
            }
        }
        _ => return Err("Unsupported operation".into()),
    }
    Ok(())
}

async fn scan(id: &str, vision: bool, sparse: bool) -> Result<(Vec<Value>, Option<ImageInput>)> {
    let mut capture = Command::new("import")
        .env_remove("QYROQ_API_KEY")
        .args(["-silent", "-window", id, "-strip", "png:-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("desktop.scan: ImageMagick import: {e}"))?;
    let mut ocr = Command::new("tesseract");
    ocr.args([
        "stdin",
        "stdout",
        "--psm",
        if sparse { "11" } else { "6" },
        "tsv",
    ])
    .env_remove("QYROQ_API_KEY")
    .env("OMP_THREAD_LIMIT", "1")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .kill_on_drop(true);
    let mut child = ocr
        .spawn()
        .map_err(|e| format!("desktop.scan: tesseract: {e}"))?;
    let mut input = child.stdin.take().ok_or("Missing OCR input")?;
    let mut image = capture.stdout.take().ok_or("Capture unavailable")?;
    let mut frame = Vec::new();
    let pipe = async {
        let mut chunk = [0u8; 16384];
        loop {
            let n = image.read(&mut chunk).await?;
            if n == 0 {
                break;
            }
            if vision {
                if frame.len() + n > MAX_IMAGE_BYTES {
                    return Err(std::io::Error::other("Resize window or use OCR only"));
                }
                frame.extend_from_slice(&chunk[..n]);
            }
            input.write_all(&chunk[..n]).await?;
        }
        drop(input);
        Ok(())
    };
    const LIMIT: u64 = 1024 * 1024;
    let mut output = child
        .stdout
        .take()
        .ok_or("Missing OCR output")?
        .take(LIMIT + 1);
    let mut bytes = Vec::new();
    let drain = async {
        if output.read_to_end(&mut bytes).await? > LIMIT as usize {
            return Err(std::io::Error::other(
                "OCR output exceeds 1 MiB. Narrow the window.",
            ));
        }
        Ok(())
    };
    let (_, _, captured, recognized) = tokio::try_join!(pipe, drain, capture.wait(), child.wait())?;
    if !captured.success() || !recognized.success() {
        return Err("Window OCR failed".into());
    }
    Ok((
        parse_words(std::str::from_utf8(&bytes)?)?,
        vision.then(|| ImageInput::screenshot(&frame)).transpose()?,
    ))
}

fn parse_words(tsv: &str) -> Result<Vec<Value>> {
    let mut words = vec![];
    for line in tsv.lines().skip(1) {
        let cols: Vec<_> = line.splitn(12, '\t').collect();
        if cols.len() != 12 || cols[0] != "5" || cols[11].trim().is_empty() {
            continue;
        }
        let x = cols[6]
            .parse::<u32>()?
            .checked_add(cols[8].parse::<u32>()? / 2)
            .ok_or("Invalid OCR x")?;
        let y = cols[7]
            .parse::<u32>()?
            .checked_add(cols[9].parse::<u32>()? / 2)
            .ok_or("Invalid OCR y")?;
        words.push(json!([x, y, cols[11]]));
        if words.len() == 180 {
            break;
        }
    }
    Ok(words)
}

pub(super) async fn execute(
    call: &Call,
    expected: &Value,
    screenshot: &mut Option<ImageInput>,
) -> Result<String> {
    let current = target(call).await?;
    if &current != expected {
        return Err("Window changed. Scan again.".into());
    }
    let id = current["id"].as_str().ok_or("Missing window ID")?;
    if call.name == "desktop.close" {
        use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask, MapState};
        let (display, _) = x11rb::connect(None)?;
        let xid = id.parse::<u32>()?;
        let protocols = display.intern_atom(false, b"WM_PROTOCOLS")?.reply()?.atom;
        let delete = display
            .intern_atom(false, b"WM_DELETE_WINDOW")?
            .reply()?
            .atom;
        let event =
            ClientMessageEvent::new(32, xid, protocols, [delete, x11rb::CURRENT_TIME, 0, 0, 0]);
        display
            .send_event(false, xid, EventMask::NO_EVENT, event)?
            .check()?;
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            match display.get_window_attributes(xid)?.reply() {
                Ok(attrs) if attrs.map_state == MapState::UNMAPPED => {
                    return Ok("Window is no longer mapped.".into());
                }
                Err(x11rb::errors::ReplyError::X11Error(e))
                    if e.error_kind == x11rb::protocol::ErrorKind::Window =>
                {
                    return Ok("Window closed.".into());
                }
                Err(err) => return Err(err.into()),
                _ => {}
            }
        }
        return Err("Close requested but not confirmed. Check for unsaved work.".into());
    }
    if call.name == "desktop.scan" {
        xdo(&["windowraise", id]).await?;
        tokio::time::sleep(Duration::from_millis(200)).await;
        for attempt in 0..2 {
            if target(call).await? != current {
                return Err("Window changed before scan".into());
            }
            let vision = call.arguments["vision"] == true;
            let (words, frame) = scan(id, vision, attempt == 0).await?;
            let phrase = call.arguments["expect"].as_str();
            if target(call).await? != current {
                return Err("Window changed during OCR. Scan again.".into());
            }
            if phrase.map_or(vision || !words.is_empty(), |s| matches_text(&words, s)) {
                *screenshot = frame;
                return Ok(json!({"target":current,"words_xy_text":words,"verified_text":phrase,"vision":vision}).to_string());
            }
            if attempt == 0 {
                tokio::time::sleep(Duration::from_millis(400)).await;
            }
        }
        return Err("OCR could not confirm the requested text after sparse and block scans. Inspect the window without repeating the action.".into());
    }
    xdo(&["windowraise", id, "windowfocus", "--sync", id]).await?;
    if xdo(&["getwindowfocus"]).await? != id || target(call).await? != current {
        return Err("Focus changed before input".into());
    }
    match call.name.as_str() {
        "desktop.click" => {
            let x = call.arguments["x"].as_u64().ok_or("Missing x")?;
            let y = call.arguments["y"].as_u64().ok_or("Missing y")?;
            if x >= current["width"].as_u64().unwrap_or_default()
                || y >= current["height"].as_u64().unwrap_or_default()
            {
                return Err("Point outside window".into());
            }
            xdo(&["mousemove", "--window", id, &x.to_string(), &y.to_string()]).await?;
            use x11rb::{connection::Connection as _, protocol::xproto::ConnectionExt};
            let (display, screen) = x11rb::connect(None)?;
            let mut hovered = display.setup().roots[screen].root;
            let target_id = id.parse::<u32>()?;
            for _ in 0..16 {
                if hovered == target_id || hovered == 0 {
                    break;
                }
                hovered = display.query_pointer(hovered)?.reply()?.child;
            }
            let pointer = display.query_pointer(target_id)?.reply()?;
            if hovered != target_id || pointer.win_x as u64 != x || pointer.win_y as u64 != y {
                return Err("Another window covers this point".into());
            }
            if target(call).await? != current || xdo(&["getwindowfocus"]).await? != id {
                return Err("Window or focus changed before click".into());
            }
            xdo(&["click", "1"]).await?;
        }
        "desktop.key" => {
            let key = field(call, "key")?;
            xdo(&["key", "--window", id, key]).await?;
        }
        "desktop.input" => {
            let text = field(call, "text")?;
            xdo(&["type", "--window", id, "--delay", "5", "--", text]).await?;
        }
        _ => return Err("Unknown input operation".into()),
    }
    Ok("Input dispatched. Inspect or scan the window to verify the result before reporting success.".into())
}

pub(super) async fn calculate(expression: &str) -> Result<String> {
    let (expr, result) = super::routines::addition(expression).ok_or("Invalid sum")?;
    let launcher = installed_launcher("Calculator")?;
    let status = Command::new("gio")
        .arg("launch")
        .arg(launcher)
        .env_remove("QYROQ_API_KEY")
        .kill_on_drop(true)
        .status()
        .await?;
    if !status.success() {
        return Err("Calculator failed to open".into());
    }
    for _ in 0..15 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        for title in ["Calculator", "Kalkulator"] {
            let action = |name: &str| Call {
                name: name.into(),
                arguments: json!({"window":title,"text":expr,"key":"Return"}),
            };
            let Ok(window) = target(&action("desktop.input")).await else {
                continue;
            };
            let pid = window["pid"].as_u64().ok_or("Missing PID")?;
            let exe = std::fs::read_link(format!("/proc/{pid}/exe"))?;
            if !matches!(
                exe.to_str(),
                Some("/usr/bin/gnome-calculator" | "/usr/bin/mate-calc" | "/usr/bin/galculator")
            ) {
                return Err("Unsupported calculator application".into());
            }
            let mut frame = None;
            execute(&action("desktop.input"), &window, &mut frame).await?;
            execute(&action("desktop.key"), &window, &mut frame).await?;
            let data = execute(&action("desktop.scan"), &window, &mut frame).await?;
            let data: Value = serde_json::from_str(&data)?;
            let words = data["words_xy_text"].as_array().ok_or("Missing OCR")?;
            if !has_equation(words, &expr, result) {
                return Err(
                    "Input sent. The equation could not be verified. Do not repeat the input."
                        .into(),
                );
            }
            return Ok(format!("Calculator shows {expr} = {result}."));
        }
    }
    Err("Could not identify a single supported X11 calculator window.".into())
}

fn has_equation(words: &[Value], expr: &str, result: i64) -> bool {
    let expected = format!("{expr}={result}");
    for start in 0..words.len() {
        let mut line = String::new();
        for word in words.iter().skip(start).take(6) {
            line.push_str(&word[2].as_str().unwrap_or_default().replace(' ', ""));
            if line == expected {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equation_needs_expression_and_result() {
        let words = [json!([1, 2, "1+1"]), json!([3, 2, "="]), json!([4, 2, "2"])];
        assert!(has_equation(&words, "1+1", 2));
        assert!(!has_equation(&words[2..], "1+1", 2));
        assert!(!has_equation(&words, "1+1", 3));
    }
    #[test]
    fn invalid_input_is_rejected_before_focus() {
        for (name, arguments) in [
            ("desktop.click", json!({"x":640,"y":0})),
            ("desktop.click", json!({"x":-1,"y":10})),
            ("desktop.key", json!({"key":"ctrl+alt+Delete"})),
            ("desktop.input", json!({"text":"hello\n"})),
            ("desktop.input", json!({"text":"a".repeat(1025)})),
        ] {
            assert!(
                validate_input(
                    &Call {
                        name: name.into(),
                        arguments
                    },
                    640,
                    480
                )
                .is_err()
            );
        }
    }

    #[test]
    fn expected_phrase_requires_whole_words() {
        let words = [json!([1, 2, "Order"]), json!([2, 3, "sent"])];
        assert!(matches_text(&words, "ORDER  sent"));
        assert!(!matches_text(&words, "send"));
        assert!(!matches_text(&words, "sen"));
    }

    #[test]
    fn ocr_centers_are_checked_and_bounded() {
        let row = "5\t1\t1\t1\t1\t1\t10\t20\t40\t12\t95\tKirim\n";
        let words = parse_words(&format!("header\n{}", row.repeat(200))).unwrap();
        assert_eq!(words.len(), 180);
        assert_eq!(words[0], json!([30, 26, "Kirim"]));
        assert!(parse_words(&format!("header\n{}", row.replace("10", "4294967295"))).is_err());
        assert!(parse_words("header\n").unwrap().is_empty());
    }
}
