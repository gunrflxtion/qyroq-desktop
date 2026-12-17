mod reasoning;
pub mod vision;
use crate::{Message, Result, SYSTEM_PROMPT};
pub use reasoning::{Effort, effort_supported};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Demo,
    Ollama,
    OpenAi,
    Anthropic,
    Gemini,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub provider: Provider,
    pub endpoint: String,
    pub model: String,
    pub output_limit: u32,
}

#[derive(Debug)]
pub struct Reply {
    pub content: String,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub metered: bool,
}

impl Config {
    pub fn validate(&self) -> Result<()> {
        if !(1..=32768).contains(&self.output_limit) {
            return Err("The output limit must be 1–32768 tokens".into());
        }
        if self.provider == Provider::Demo {
            return Ok(());
        }
        if self.model.trim().is_empty() {
            return Err("Enter a model name".into());
        }
        let url = reqwest::Url::parse(&self.endpoint).map_err(|_| "Invalid endpoint")?;
        let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if url.scheme() != "https" && !(url.scheme() == "http" && local) {
            return Err("Use HTTPS. HTTP is allowed only for local loopback addresses.".into());
        }
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("The endpoint cannot contain credentials, a query, or a fragment".into());
        }
        Ok(())
    }
}

pub async fn complete(config: Config, messages: Vec<Message>) -> Result<Reply> {
    complete_with_system(config, messages, SYSTEM_PROMPT, None).await
}

#[cfg(windows)]
pub async fn api_key(provider: Provider) -> Result<String> {
    if let Ok(key) = std::env::var("QYROQ_API_KEY")
        && !key.is_empty()
    {
        return Ok(key);
    }
    crate::win::load(provider.key_name())
}
#[cfg(unix)]
pub async fn api_key(provider: Provider) -> Result<String> {
    if let Ok(key) = std::env::var("QYROQ_API_KEY")
        && !key.is_empty()
    {
        return Ok(key);
    }
    let output = tokio::process::Command::new("/usr/bin/secret-tool")
        .args([
            "lookup",
            "application",
            "io.qyroq.Desktop",
            "provider",
            provider.key_name(),
        ])
        .kill_on_drop(true)
        .output()
        .await;
    if let Ok(output) = output
        && output.status.success()
    {
        let key = String::from_utf8(output.stdout)?.trim().to_owned();
        if !key.is_empty() {
            return Ok(key);
        }
    }
    Err("Save an API key in Secret Service or set QYROQ_API_KEY".into())
}

impl Provider {
    pub fn key_name(self) -> &'static str {
        match self {
            Self::Demo => "demo",
            Self::Ollama => "ollama",
            Self::OpenAi => "openai",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
        }
    }
}

#[cfg(windows)]
pub async fn save_key(provider: Provider, key: String) -> Result<()> {
    crate::win::save(provider.key_name(), &key)
}
#[cfg(unix)]
pub async fn save_key(provider: Provider, key: String) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    if key.trim().is_empty() || key.len() > 16384 {
        return Err("Invalid API key".into());
    }
    let mut child = tokio::process::Command::new("/usr/bin/secret-tool")
        .args([
            "store",
            "--label=Qyroq API key",
            "application",
            "io.qyroq.Desktop",
            "provider",
            provider.key_name(),
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| "Install libsecret-tools to use Secret Service")?;
    child
        .stdin
        .take()
        .ok_or("Standard input is unavailable")?
        .write_all(key.as_bytes())
        .await?;
    if !child.wait().await?.success() {
        return Err("Secret Service could not save the API key".into());
    }
    Ok(())
}

pub async fn complete_with_system(
    config: Config,
    messages: Vec<Message>,
    system: &str,
    red_team: Option<&crate::red_team::RedTeam>,
) -> Result<Reply> {
    transport(config, messages, system, None, None, (0, &[]), red_team).await
}

pub async fn stream(
    config: Config,
    messages: Vec<Message>,
    events: std::sync::mpsc::Sender<crate::agent::Event>,
) -> Result<Reply> {
    transport(
        config,
        messages,
        SYSTEM_PROMPT,
        Some(events),
        None,
        (0, &[]),
        None,
    )
    .await
}

pub async fn complete_with_effort(
    config: Config,
    messages: Vec<Message>,
    system: &str,
    effort: Option<Effort>,
    red_team: Option<&crate::red_team::RedTeam>,
) -> Result<Reply> {
    complete_with_images(config, messages, system, effort, (0, &[]), red_team).await
}

pub(crate) async fn complete_with_images(
    config: Config,
    messages: Vec<Message>,
    system: &str,
    effort: Option<Effort>,
    images: (usize, &[vision::ImageInput]),
    red_team: Option<&crate::red_team::RedTeam>,
) -> Result<Reply> {
    transport(config, messages, system, None, effort, images, red_team).await
}

#[derive(Debug)]
pub(crate) struct IncompleteReply(&'static str);

impl std::fmt::Display for IncompleteReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for IncompleteReply {}

async fn send_with_retry(request: reqwest::RequestBuilder) -> Result<reqwest::Response> {
    for attempt in 0..=2 {
        let response = request
            .try_clone()
            .ok_or("Cannot retry this request")?
            .send()
            .await;
        if attempt < 2 {
            let delay = match &response {
                Err(error) if error.is_connect() => Some(1 << attempt),
                Ok(response)
                    if matches!(response.status().as_u16(), 408 | 429 | 500 | 502..=504) =>
                {
                    match response.headers().get(reqwest::header::RETRY_AFTER) {
                        Some(header) => header.to_str().ok().and_then(|v| v.parse::<u64>().ok()),
                        None => Some(2 << attempt),
                    }
                }
                _ => None,
            };
            if let Some(seconds) = delay.filter(|&seconds| seconds <= 60) {
                drop(response);
                tokio::time::sleep(Duration::from_secs(seconds)).await;
                continue;
            }
        }
        return response.map_err(|error| {
            if error.is_timeout() {
                IncompleteReply("The provider request timed out.").into()
            } else {
                "Could not reach the provider. Check the endpoint and network.".into()
            }
        });
    }
    unreachable!()
}

async fn transport(
    config: Config,
    messages: Vec<Message>,
    system: &str,
    events: Option<std::sync::mpsc::Sender<crate::agent::Event>>,
    effort: Option<Effort>,
    images: (usize, &[vision::ImageInput]),
    red_team: Option<&crate::red_team::RedTeam>,
) -> Result<Reply> {
    config.validate()?;
    if config.provider == Provider::Demo {
        return Ok(Reply {
            content: "LOCAL DEMO · No AI model configured\n\nThe task goal and checkpoint were saved.\n\n1. Describe the desired outcome.\n2. Choose a workspace and access level.\n3. Configure Ollama or an OpenAI-compatible provider in Settings to receive AI responses.\n\nThis demo uses a fixed example.".into(),
            input_tokens: 0, output_tokens: 0, metered: false,
        });
    }
    let system = red_team
        .map(|rt| rt.system_with_suffix(system))
        .unwrap_or_else(|| system.to_owned());
    let mut context = vec![Message {
        role: "system".into(),
        content: system.clone(),
    }];
    context.extend(messages);
    if let Some(rt) = red_team
        && config.provider != Provider::Ollama
    {
        rt.apply_prefill(&mut context);
    }
    let ollama = config.provider == Provider::Ollama;
    let mut payload = if config.provider == Provider::Anthropic {
        json!({"model":config.model,"system":system,"messages":context.iter().skip(1).collect::<Vec<_>>(),"max_tokens":config.output_limit})
    } else if config.provider == Provider::Gemini {
        json!({"system_instruction":{"parts":[{"text":system}]},"contents":context.iter().skip(1).map(|m|json!({"role":if m.role=="assistant" {"model"} else {"user"},"parts":[{"text":m.content}]})).collect::<Vec<_>>(),"generationConfig":{"maxOutputTokens":config.output_limit}})
    } else if ollama {
        json!({"model":config.model,"messages":context,"stream":false,"options":{"num_predict":config.output_limit}})
    } else {
        json!({"model":config.model,"messages":context,"stream":false,"max_tokens":config.output_limit})
    };
    vision::apply(config.provider, &mut payload, images.0, images.1)?;
    reasoning::apply(&config, effort, &mut payload);
    // Red Team Mode: logit bias only applies to OpenAI-compatible payloads
    // (Ollama/Anthropic/Gemini use different request shapes).
    if let Some(rt) = red_team
        && !matches!(
            config.provider,
            Provider::Anthropic | Provider::Gemini | Provider::Ollama
        )
    {
        rt.apply_logit_bias(&mut payload);
    }
    if events.is_some() && config.provider != Provider::Gemini {
        payload["stream"] = Value::Bool(true);
        if config.provider == Provider::OpenAi {
            payload["stream_options"] = json!({"include_usage":true});
        }
    }
    if config.provider == Provider::OpenAi
        && reqwest::Url::parse(&config.endpoint)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .as_deref()
            == Some("api.openai.com")
    {
        payload
            .as_object_mut()
            .ok_or("Invalid request payload")?
            .remove("max_tokens");
        payload["max_completion_tokens"] = json!(config.output_limit);
    }
    let url = format!(
        "{}/{}",
        config.endpoint.trim_end_matches('/'),
        if config.provider == Provider::Anthropic {
            "messages"
        } else if config.provider == Provider::Gemini {
            ""
        } else if ollama {
            "api/chat"
        } else {
            "chat/completions"
        }
    );
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(300))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let url = if config.provider == Provider::Gemini {
        if !config
            .model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err("Invalid Gemini model name".into());
        }
        format!(
            "{}/models/{}:{}",
            config.endpoint.trim_end_matches('/'),
            config.model,
            if events.is_some() {
                "streamGenerateContent?alt=sse"
            } else {
                "generateContent"
            }
        )
    } else {
        url
    };
    let mut request = client.post(url);
    if config.provider == Provider::Anthropic {
        request = request
            .header("x-api-key", config_key(&config).await?)
            .header("anthropic-version", "2026-10-21");
    } else if config.provider == Provider::Gemini {
        request = request.header("x-goog-api-key", config_key(&config).await?);
    } else if config.provider == Provider::OpenAi {
        request = request.bearer_auth(config_key(&config).await?);
    }
    let mut response = loop {
        let request = request
            .try_clone()
            .ok_or("Could not copy the provider request for retry")?;
        let mut response = send_with_retry(request.json(&payload)).await?;
        let status = response.status();
        if status.is_success() {
            break response;
        }
        if status.as_u16() == 429 {
            return Err("HTTP 429: The provider rate limit or quota was reached. Check your account quota and wait before retrying.".into());
        }
        if matches!(status.as_u16(), 400 | 422) && payload.get("reasoning_effort").is_some() {
            let mut error = Vec::new();
            while let Some(chunk) = response.chunk().await? {
                if error.len() + chunk.len() > 8 * 1024 {
                    break;
                }
                error.extend_from_slice(&chunk);
            }
            let detail = String::from_utf8_lossy(&error).to_ascii_lowercase();
            if detail.contains("reasoning_effort")
                && [
                    "unsupported",
                    "not supported",
                    "unknown",
                    "unrecognized",
                    "invalid",
                ]
                .iter()
                .any(|marker| detail.contains(marker))
            {
                payload
                    .as_object_mut()
                    .expect("OpenAI payload is an object")
                    .remove("reasoning_effort");
                continue;
            }
        }
        let detail = match status.as_u16() {
            401 | 403 => "check the API key and model permissions",
            402 => "check your provider balance and billing",
            404 => "check the endpoint and model name",
            _ if status.is_server_error() => "the provider service is unavailable",
            _ => "check the request parameters and model compatibility",
        };
        return Err(format!("The provider returned HTTP {}: {detail}", status.as_u16()).into());
    };
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let streaming = events.is_some()
        && (content_type.contains("event-stream") || content_type.contains("ndjson"));
    let mut state = StreamState::default();
    let mut event_data = String::new();
    let mut total = 0;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| {
        IncompleteReply("The provider connection closed before the answer was complete.")
    })? {
        total += chunk.len();
        if total > 1024 * 1024 {
            return Err("The response exceeds the 1 MiB limit".into());
        }
        bytes.extend_from_slice(&chunk);
        if streaming {
            let mut consumed = 0;
            while let Some(end) = bytes[consumed..].iter().position(|b| *b == b'\n') {
                let next = consumed + end + 1;
                let line =
                    std::str::from_utf8(&bytes[consumed..next])?.trim_end_matches(['\n', '\r']);
                consumed = next;
                if content_type.contains("ndjson") {
                    if !line.is_empty() {
                        state.push(
                            &serde_json::from_str(line)?,
                            config.provider,
                            events.as_ref(),
                        )?;
                    }
                } else if let Some(data) = line.strip_prefix("data:") {
                    event_data.push_str(data.trim_start());
                    event_data.push('\n');
                } else if line.is_empty() {
                    state.event(&mut event_data, config.provider, events.as_ref())?;
                }
            }
            bytes.drain(..consumed);
        }
    }
    if streaming {
        if content_type.contains("ndjson") && !bytes.is_empty() {
            state.push(
                &serde_json::from_slice(&bytes)?,
                config.provider,
                events.as_ref(),
            )?;
        } else {
            if let Ok(line) = std::str::from_utf8(&bytes)
                && let Some(data) = line.strip_prefix("data:")
            {
                event_data.push_str(data.trim());
            }
            state.event(&mut event_data, config.provider, events.as_ref())?;
        }
        if !state.done {
            return Err("The stream ended early. The reply was not saved as complete.".into());
        }
        if state.content.trim().is_empty() {
            return Err("The stream returned no text".into());
        }
        return Ok(Reply {
            content: state.content,
            input_tokens: state.input.unwrap_or(0).min(u32::MAX as u64) as u32,
            output_tokens: state.output.unwrap_or(0).min(u32::MAX as u64) as u32,
            metered: state.input.is_some() && state.output.is_some(),
        });
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|error| -> crate::Error {
        if error.is_eof() {
            IncompleteReply("The provider response ended before the JSON was complete.").into()
        } else {
            "The provider did not return valid JSON".into()
        }
    })?;
    if config.provider == Provider::Anthropic || config.provider == Provider::Gemini {
        let (content, _input, _output) = if config.provider == Provider::Anthropic {
            (
                value
                    .get("content")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|i| i.get("text").and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default(),
                value.pointer("/usage/input_tokens"),
                value.pointer("/usage/output_tokens"),
            )
        } else {
            (
                value
                    .pointer("/candidates/0/content/parts")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|i| i.get("text").and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default(),
                value.pointer("/usageMetadata/promptTokenCount"),
                value.pointer("/usageMetadata/candidatesTokenCount"),
            )
        };
        if content.trim().is_empty() {
            return Err("The provider returned no text".into());
        }
        let (input, output) = usage_counts(&value, config.provider);
        Ok(Reply {
            content,
            input_tokens: input.unwrap_or(0).min(u32::MAX as u64) as u32,
            output_tokens: output.unwrap_or(0).min(u32::MAX as u64) as u32,
            metered: input.is_some() && output.is_some(),
        })
    } else {
        parse_reply(&value, ollama)
    }
}

#[derive(Default)]
struct StreamState {
    content: String,
    input: Option<u64>,
    output: Option<u64>,
    done: bool,
}
impl StreamState {
    fn event(
        &mut self,
        data: &mut String,
        provider: Provider,
        events: Option<&std::sync::mpsc::Sender<crate::agent::Event>>,
    ) -> Result<()> {
        let raw = data.trim();
        if raw == "[DONE]" {
            self.done = true;
        }
        if !raw.is_empty() && raw != "[DONE]" {
            self.push(&serde_json::from_str(raw)?, provider, events)?;
        }
        data.clear();
        Ok(())
    }
    fn push(
        &mut self,
        value: &Value,
        provider: Provider,
        events: Option<&std::sync::mpsc::Sender<crate::agent::Event>>,
    ) -> Result<()> {
        if value.get("error").is_some()
            || value.get("type").and_then(Value::as_str) == Some("error")
        {
            return Err("The provider reported a streaming error".into());
        }
        self.done |= value.get("done").and_then(Value::as_bool) == Some(true)
            || value
                .pointer("/choices/0/finish_reason")
                .is_some_and(|v| !v.is_null())
            || value.get("type").and_then(Value::as_str) == Some("message_stop")
            || value.pointer("/candidates/0/finishReason").is_some();
        let (text, _input, _output) = match provider {
            Provider::Ollama => (
                value
                    .pointer("/message/content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                value.get("prompt_eval_count"),
                value.get("eval_count"),
            ),
            Provider::Anthropic => (
                value
                    .pointer("/delta/text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                value
                    .pointer("/message/usage/input_tokens")
                    .or_else(|| value.pointer("/usage/input_tokens")),
                value.pointer("/usage/output_tokens"),
            ),
            Provider::Gemini => (
                value
                    .pointer("/candidates/0/content/parts")
                    .and_then(Value::as_array)
                    .map(|parts| {
                        parts
                            .iter()
                            .filter_map(|p| p.get("text").and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join("")
                    })
                    .unwrap_or_default(),
                value.pointer("/usageMetadata/promptTokenCount"),
                value.pointer("/usageMetadata/candidatesTokenCount"),
            ),
            _ => (
                answer_text(value.pointer("/choices/0/delta/content")),
                value.pointer("/usage/prompt_tokens"),
                value.pointer("/usage/completion_tokens"),
            ),
        };
        let (input, output) = usage_counts(value, provider);
        if let Some(n) = input {
            self.input = Some(n);
        }
        if let Some(n) = output {
            self.output = Some(n);
        }
        if !text.is_empty() {
            self.content.push_str(&text);
            if let Some(events) = events {
                let _ = events.send(crate::agent::Event::Delta(text));
            }
        }
        Ok(())
    }
}

fn usage_counts(value: &Value, provider: Provider) -> (Option<u64>, Option<u64>) {
    match provider {
        Provider::Ollama => (
            value.get("prompt_eval_count").and_then(Value::as_u64),
            value.get("eval_count").and_then(Value::as_u64),
        ),
        Provider::Anthropic => {
            let usage = value
                .get("usage")
                .or_else(|| value.pointer("/message/usage"));
            let input = usage.and_then(|u| {
                u.get("input_tokens").and_then(Value::as_u64).map(|n| {
                    n.saturating_add(
                        u.get("cache_creation_input_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                    )
                    .saturating_add(
                        u.get("cache_read_input_tokens")
                            .and_then(Value::as_u64)
                            .unwrap_or(0),
                    )
                })
            });
            (
                input,
                usage
                    .and_then(|u| u.get("output_tokens"))
                    .and_then(Value::as_u64),
            )
        }
        Provider::Gemini => {
            let usage = &value["usageMetadata"];
            let input = usage.get("promptTokenCount").and_then(Value::as_u64);
            let output = usage
                .get("totalTokenCount")
                .and_then(Value::as_u64)
                .zip(input)
                .and_then(|(total, input)| total.checked_sub(input))
                .or_else(|| {
                    usage
                        .get("candidatesTokenCount")
                        .and_then(Value::as_u64)
                        .map(|n| {
                            n.saturating_add(
                                usage
                                    .get("thoughtsTokenCount")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(0),
                            )
                        })
                });
            (input, output)
        }
        _ => (
            value
                .pointer("/usage/prompt_tokens")
                .and_then(Value::as_u64),
            value
                .pointer("/usage/completion_tokens")
                .and_then(Value::as_u64),
        ),
    }
}

fn answer_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter(|part| matches!(part["type"].as_str(), Some("text" | "output_text")))
            .filter_map(|part| part["text"].as_str())
            .collect(),
        _ => String::new(),
    }
}

fn parse_reply(value: &Value, ollama: bool) -> Result<Reply> {
    let content = answer_text(if ollama {
        value.pointer("/message/content")
    } else {
        value.pointer("/choices/0/message/content")
    });
    if content.trim().is_empty() {
        // A reasoning model can exhaust its output budget before emitting text.
        let length_cutoff = !ollama
            && value
                .pointer("/choices/0/finish_reason")
                .and_then(Value::as_str)
                == Some("length");
        if !ollama
            && let Some(message) = value.pointer("/choices/0/message")
            && (!message["refusal"].is_null()
                || !message["tool_calls"].is_null()
                || !message["function_call"].is_null())
        {
            return Err("Provider returned a refusal or an unsupported tool request".into());
        }
        if length_cutoff {
            return Err(IncompleteReply("The model used its output limit on reasoning. Select Max or request a shorter response.").into());
        }
        if matches!(
            value
                .pointer("/choices/0/finish_reason")
                .and_then(Value::as_str),
            None | Some("stop")
        ) && value
            .pointer("/choices/0/message")
            .is_some_and(|m| m.is_object() && m["refusal"].is_null() && m["tool_calls"].is_null())
            || ollama
                && value["done"] == true
                && value["message"].is_object()
                && value["message"]["tool_calls"].is_null()
                && value["message"]["refusal"].is_null()
        {
            return Err(IncompleteReply("The provider returned an empty answer.").into());
        }
        return Err("The provider returned no text".into());
    }
    let input = if ollama {
        value.get("prompt_eval_count")
    } else {
        value.pointer("/usage/prompt_tokens")
    }
    .and_then(Value::as_u64);
    let output = if ollama {
        value.get("eval_count")
    } else {
        value.pointer("/usage/completion_tokens")
    }
    .and_then(Value::as_u64);
    Ok(Reply {
        content,
        input_tokens: input.unwrap_or(0).min(u32::MAX as u64) as u32,
        output_tokens: output.unwrap_or(0).min(u32::MAX as u64) as u32,
        metered: input.is_some() && output.is_some(),
    })
}

pub async fn models(config: Config, key: Option<String>) -> Result<Vec<String>> {
    tokio::time::timeout(Duration::from_secs(15), model_list(config, key))
        .await
        .map_err(|_| "Connection test timed out")?
}
async fn model_list(config: Config, key: Option<String>) -> Result<Vec<String>> {
    if config.provider == Provider::Demo {
        return Ok(vec!["demo".into()]);
    }
    let mut check = config.clone();
    check.model = "connection-test".into();
    check.validate()?;
    let local = config.provider == Provider::Ollama;
    let url = format!(
        "{}{}",
        config.endpoint.trim_end_matches('/'),
        if local { "/api/tags" } else { "/models" }
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let mut request = client.get(url);
    if !local {
        let key = match key.filter(|k| !k.trim().is_empty()) {
            Some(key) => key,
            None => config_key(&config).await?,
        };
        request = match config.provider {
            Provider::Anthropic => request
                .header("x-api-key", key)
                .header("anthropic-version", "2026-10-21"),
            Provider::Gemini => request.header("x-goog-api-key", key),
            _ => request.bearer_auth(key),
        };
    }
    let response = send_with_retry(request).await?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("Connection failed: HTTP {status}").into());
    }
    let mut response = response;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if bytes.len() + chunk.len() > 1_048_576 {
            return Err("Model list exceeds 1 MiB".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let data: Value = serde_json::from_slice(&bytes)?;
    let entries = data
        .get(if local || config.provider == Provider::Gemini {
            "models"
        } else {
            "data"
        })
        .and_then(Value::as_array)
        .ok_or("Provider returned an invalid model list")?;
    let mut names = entries
        .iter()
        .filter_map(|entry| {
            entry
                .get(if local || config.provider == Provider::Gemini {
                    "name"
                } else {
                    "id"
                })
                .and_then(Value::as_str)
        })
        .map(|s| s.trim_start_matches("models/").to_owned())
        .collect::<Vec<_>>();
    names.sort();
    names.dedup();
    Ok(names)
}

#[cfg(windows)]
pub async fn config_key(config: &Config) -> Result<String> {
    if let Ok(key) = std::env::var("QYROQ_API_KEY")
        && !key.is_empty()
    {
        return Ok(key);
    }
    if let Ok(key) = crate::win::load(&format!(
        "{}:{}",
        config.provider.key_name(),
        config.endpoint.trim_end_matches('/')
    )) {
        return Ok(key);
    }
    let standard = match config.provider {
        Provider::OpenAi => "https://api.openai.com/v1",
        Provider::Anthropic => "https://api.anthropic.com",
        Provider::Gemini => "https://generativelanguage.googleapis.com/v1beta",
        _ => "",
    };
    if config.endpoint.trim_end_matches('/') == standard {
        return api_key(config.provider).await;
    }
    Err("Save a key for this endpoint in Providers".into())
}
#[cfg(unix)]
pub async fn config_key(config: &Config) -> Result<String> {
    if let Ok(key) = std::env::var("QYROQ_API_KEY")
        && !key.is_empty()
    {
        return Ok(key);
    }
    let output = tokio::process::Command::new("/usr/bin/secret-tool")
        .args([
            "lookup",
            "application",
            "io.qyroq.Desktop",
            "provider",
            config.provider.key_name(),
            "endpoint",
            config.endpoint.trim_end_matches('/'),
        ])
        .kill_on_drop(true)
        .output()
        .await;
    if let Ok(output) = output
        && output.status.success()
    {
        let key = String::from_utf8(output.stdout)?.trim().to_owned();
        if !key.is_empty() {
            return Ok(key);
        }
    }
    let standard = match config.provider {
        Provider::OpenAi => "https://api.openai.com/v1",
        Provider::Anthropic => "https://api.anthropic.com/v1",
        Provider::Gemini => "https://generativelanguage.googleapis.com/v1beta",
        _ => "",
    };
    if config.endpoint.trim_end_matches('/') == standard {
        return api_key(config.provider).await;
    }
    Err("API key unavailable for this endpoint; save it in Providers".into())
}
#[cfg(windows)]
pub async fn save_config_key(config: &Config, key: String) -> Result<()> {
    crate::win::save(
        &format!(
            "{}:{}",
            config.provider.key_name(),
            config.endpoint.trim_end_matches('/')
        ),
        &key,
    )
}
#[cfg(unix)]
pub async fn save_config_key(config: &Config, key: String) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    if key.trim().is_empty() || key.len() > 16384 {
        return Err("Invalid API key".into());
    }
    let mut child = tokio::process::Command::new("/usr/bin/secret-tool")
        .args([
            "store",
            "--label=Qyroq API key",
            "application",
            "io.qyroq.Desktop",
            "provider",
            config.provider.key_name(),
            "endpoint",
            config.endpoint.trim_end_matches('/'),
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or("Credential service input unavailable")?
        .write_all(key.as_bytes())
        .await?;
    let status = tokio::time::timeout(Duration::from_secs(30), child.wait())
        .await
        .map_err(|_| "Credential service timed out")??;
    if !status.success() {
        return Err("Secret Service could not save the API key; unlock your keyring".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_usage_includes_thinking_and_cache_tokens() {
        assert_eq!(
            usage_counts(
                &json!({"usageMetadata":{"promptTokenCount":7,"candidatesTokenCount":3,"thoughtsTokenCount":9,"totalTokenCount":19}}),
                Provider::Gemini
            ),
            (Some(7), Some(12))
        );
        assert_eq!(
            usage_counts(
                &json!({"usage":{"input_tokens":7,"cache_creation_input_tokens":2,"cache_read_input_tokens":4,"output_tokens":3}}),
                Provider::Anthropic
            ),
            (Some(13), Some(3))
        );
        assert_eq!(usage_counts(&json!({}), Provider::Gemini), (None, None));
    }

    #[test]
    fn endpoint_policy_rejects_plaintext_cloud_and_embedded_secrets() {
        for endpoint in [
            "http://example.com",
            "https://key@example.com",
            "https://example.com?key=secret",
            "file:///etc/passwd",
        ] {
            let config = Config {
                provider: Provider::Ollama,
                endpoint: endpoint.into(),
                model: "test".into(),
                output_limit: 1024,
            };
            assert!(config.validate().is_err(), "{endpoint}");
        }
        assert!(
            Config {
                provider: Provider::Ollama,
                endpoint: "http://127.0.0.1:11434".into(),
                model: "test".into(),
                output_limit: 1024
            }
            .validate()
            .is_ok()
        );
    }

    #[test]
    fn empty_content_with_length_cutoff_names_the_cause() {
        let err = parse_reply(
            &json!({"choices":[{"message":{"content":null},"finish_reason":"length"}]}),
            false,
        )
        .unwrap_err();
        assert!(err.to_string().contains("used its output limit"), "{err}");
        assert!(parse_reply(&json!({"error":"missing model"}), false).is_err());
    }

    #[test]
    fn reads_visible_content_parts() {
        let parts = json!([{"type":"text","text":"First "},{"type":"reasoning","text":"hidden"},{"type":"output_text","text":"second"}]);
        let reply =
            parse_reply(&json!({"choices":[{"message":{"content":parts}}]}), false).unwrap();
        assert_eq!(reply.content, "First second");
    }

    #[test]
    fn parses_both_provider_schemas_and_missing_usage() {
        let reply = parse_reply(
            &json!({"message":{"content":"local"},"eval_count":12,"prompt_eval_count":4}),
            true,
        )
        .unwrap();
        assert_eq!(reply.output_tokens, 12);
        assert!(reply.metered);
        let reply =
            parse_reply(&json!({"choices":[{"message":{"content":"cloud"}}]}), false).unwrap();
        assert_eq!(reply.content, "cloud");
        assert!(!reply.metered);
        assert!(parse_reply(&json!({"error":"missing model"}), false).is_err());
    }
}
