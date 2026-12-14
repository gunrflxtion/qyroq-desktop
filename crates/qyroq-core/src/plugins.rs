use crate::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const TOOLS: &str = "plugin.list {}; plugin.tools {plugin}; plugin.call {plugin,tool,arguments}. Use only enabled local plugins relevant to the user's request.";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plugin {
    pub name: String,
    pub argv: Vec<String>,
    #[serde(default)]
    pub enabled: bool,
}

pub fn parse(input: &str) -> Result<Vec<Plugin>> {
    if input.len() > 64 * 1024 {
        return Err("Plugin configuration exceeds 64 KiB.".into());
    }
    let plugins: Vec<Plugin> = serde_json::from_str(input)?;
    let mut names = HashSet::new();
    if plugins.len() > 16
        || plugins.iter().any(|plugin| {
            plugin.name.is_empty()
                || plugin.name.len() > 40
                || !plugin
                    .name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                || !names.insert(plugin.name.as_str())
                || plugin.argv.is_empty()
                || plugin.argv[0].trim().is_empty()
                || plugin.argv.len() > 32
                || plugin
                    .argv
                    .iter()
                    .any(|arg| arg.contains('\0') || arg.len() > 4096)
        })
    {
        return Err(
            "Use up to 16 unique plugin names and a nonempty executable argv for each.".into(),
        );
    }
    Ok(plugins)
}
