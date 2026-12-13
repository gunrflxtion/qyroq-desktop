use super::{Config, Provider};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effort {
    Low,
    High,
    Max,
}
impl Effort {
    fn key(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::High => "high",
            Self::Max => "max",
        }
    }
}
pub fn effort_supported(config: &Config) -> bool {
    let model = config.model.to_ascii_lowercase();
    match config.provider {
        Provider::OpenAi => {
            let standard = reqwest::Url::parse(&config.endpoint)
                .ok()
                .is_some_and(|url| url.host_str() == Some("api.openai.com"));
            !standard
                || model.starts_with("gpt-5")
                || model.starts_with("gpt-6")
                || model.starts_with("o1")
                || model.starts_with("o3")
                || model.starts_with("o4")
        }
        Provider::Anthropic => [
            "claude-3-7",
            "claude-sonnet-4",
            "claude-opus-4",
            "claude-haiku-4",
            "claude-sonnet-5",
            "claude-opus-5",
            "claude-haiku-5",
            "claude-fable",
            "claude-mythos",
        ]
        .iter()
        .any(|prefix| model.starts_with(prefix)),
        Provider::Gemini => ["gemini-2.5", "gemini-3", "gemini-4"]
            .iter()
            .any(|prefix| model.starts_with(prefix)),
        Provider::Ollama => model.starts_with("gpt-oss"),
        Provider::Demo => false,
    }
}
pub(super) fn apply(config: &Config, effort: Option<Effort>, payload: &mut Value) {
    let Some(effort) = effort.filter(|_| effort_supported(config)) else {
        return;
    };
    let model = config.model.to_ascii_lowercase();
    let budget = match effort {
        Effort::Low => 1024,
        Effort::High => 4096,
        Effort::Max => u32::MAX,
    }
    .min(config.output_limit.saturating_sub(1024).max(1024));
    match config.provider {
        Provider::OpenAi => {
            let value = if effort == Effort::Max {
                if model.starts_with("o1")
                    || model.starts_with("o3")
                    || model.starts_with("o4")
                    || model == "gpt-5"
                    || model.starts_with("gpt-5-202")
                    || model.starts_with("gpt-5-mini")
                    || model.starts_with("gpt-5-nano")
                    || model.starts_with("gpt-5.1")
                {
                    "high"
                } else if model.starts_with("gpt-5.2") || model.starts_with("gpt-5.3") {
                    "xhigh"
                } else {
                    "max"
                }
            } else {
                effort.key()
            };
            payload["reasoning_effort"] = json!(value);
        }
        Provider::Anthropic => {
            let adaptive = [
                "claude-opus-5",
                "claude-sonnet-5",
                "claude-haiku-5",
                "claude-5",
            ]
            .iter()
            .any(|prefix| model.starts_with(prefix))
                || model.contains("fable")
                || model.contains("mythos")
                || [
                    "opus-4-6",
                    "opus-4.6",
                    "opus-4-7",
                    "opus-4.7",
                    "opus-4-8",
                    "opus-4.8",
                    "sonnet-4-6",
                    "sonnet-4.6",
                ]
                .iter()
                .any(|part| model.contains(part));
            if adaptive {
                payload["thinking"] = json!({"type":"adaptive"});
                payload["output_config"] = json!({"effort":effort.key()});
            } else if config.output_limit > 1024 {
                payload["thinking"] = json!({"type":"enabled","budget_tokens":budget});
            }
        }
        Provider::Gemini => {
            if model.starts_with("gemini-2.5") {
                payload["generationConfig"]["thinkingConfig"] = json!({"thinkingBudget":budget});
            } else {
                payload["generationConfig"]["thinkingConfig"] =
                    json!({"thinkingLevel":if effort==Effort::Low{"LOW"}else{"HIGH"}});
            }
        }
        Provider::Ollama => {
            payload["think"] = json!(if effort == Effort::Low { "low" } else { "high" })
        }
        Provider::Demo => {}
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn effort_uses_native_provider_fields_and_skips_unsupported_models() {
        let mut config = Config {
            provider: Provider::OpenAi,
            endpoint: "https://api.openai.com/v1".into(),
            model: "gpt-4o".into(),
            output_limit: 8192,
        };
        let mut p = json!({});
        apply(&config, Some(Effort::Max), &mut p);
        assert_eq!(p, json!({}));
        config.model = "gpt-5.2".into();
        apply(&config, Some(Effort::Max), &mut p);
        assert_eq!(p["reasoning_effort"], "xhigh");
        config.model = "custom-reasoner".into();
        config.endpoint = "https://example.com/v1".into();
        apply(&config, Some(Effort::Max), &mut p);
        assert_eq!(p["reasoning_effort"], "max");
        config.provider = Provider::Anthropic;
        config.model = "claude-3-7-sonnet".into();
        p = json!({});
        apply(&config, Some(Effort::High), &mut p);
        assert_eq!(p["thinking"]["budget_tokens"], 4096);
        config.model = "claude-sonnet-4-6".into();
        p = json!({});
        apply(&config, Some(Effort::Max), &mut p);
        assert_eq!(p["thinking"]["type"], "adaptive");
        assert_eq!(p["output_config"]["effort"], "max");
        config.provider = Provider::Gemini;
        config.model = "gemini-2.5-pro".into();
        p = json!({"generationConfig":{}});
        apply(&config, Some(Effort::Max), &mut p);
        assert_eq!(
            p["generationConfig"]["thinkingConfig"]["thinkingBudget"],
            7168
        );
        config.model = "gemini-3-pro".into();
        p = json!({"generationConfig":{}});
        apply(&config, Some(Effort::Low), &mut p);
        assert_eq!(
            p["generationConfig"]["thinkingConfig"]["thinkingLevel"],
            "LOW"
        );
    }
}
