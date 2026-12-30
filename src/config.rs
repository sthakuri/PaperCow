//! Settings: API keys, AI provider and score weights. Stored in the data
//! folder; environment variables win over the file.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    None,
    Anthropic,
    /// Any server that speaks the OpenAI chat-completions format, e.g. Ollama.
    Openai,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    pub openalex_key: String,
    pub s2_key: String,
    pub provider: Provider,
    pub model: String,
    pub anthropic_key: String,
    pub openai_key: String,
    pub openai_base: String,
    /// Longest paper text sent to the model, in characters. 0 = provider default.
    pub context_chars: usize,
    pub weights: BTreeMap<String, f64>,
    /// "" (off), "local" (the Zotero app on this computer) or "web" (zotero.org).
    pub zotero_mode: String,
    pub zotero_user: String,
    pub zotero_key: String,
    /// The linked library: "" for the user's own, or a group ID.
    pub zotero_group: String,
    pub zotero_group_name: String,
    /// The linked collection's key and name.
    pub zotero_collection: String,
    pub zotero_collection_name: String,
    /// A .bib file kept up to date with the library. "" = off.
    pub bib_file: String,
    /// Don't look for new papers and published versions by itself.
    pub no_auto_check: bool,
}

pub const DEFAULT_CLAUDE_MODEL: &str = "claude-opus-5-6";

impl Settings {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("settings.json");
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(&path)?;
        serde_json::from_str(&raw).with_context(|| format!("{} is not valid JSON", path.display()))
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        let path = dir.join("settings.json");
        let tmp = dir.join("settings.json.tmp");
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600); // holds API keys
        }
        use std::io::Write;
        opts.open(&tmp)?.write_all(&serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    /// Settings with environment variables applied. Never saved back to disk.
    pub fn effective(&self) -> Self {
        let mut s = self.clone();
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        if let Some(v) = env("OPENALEX_API_KEY") { s.openalex_key = v }
        if let Some(v) = env("S2_API_KEY") { s.s2_key = v }
        if let Some(v) = env("ANTHROPIC_API_KEY") {
            s.anthropic_key = v;
            if s.provider == Provider::None { s.provider = Provider::Anthropic }
        }
        if let Some(v) = env("OPENAI_API_KEY") { s.openai_key = v }
        if let Some(v) = env("ZOTERO_API_KEY") { s.zotero_key = v }
        if s.provider == Provider::Anthropic && s.model.is_empty() {
            s.model = DEFAULT_CLAUDE_MODEL.into();
        }
        if s.openai_base.is_empty() {
            s.openai_base = "https://api.openai.com/v1".into();
        }
        if s.context_chars == 0 {
            s.context_chars = if s.provider == Provider::Anthropic { 400_000 } else { 48_000 };
        }
        s
    }

    pub fn ai_ready(&self) -> bool {
        match self.provider {
            Provider::None => false,
            Provider::Anthropic => !self.anthropic_key.is_empty(),
            Provider::Openai => !self.model.is_empty(),
        }
    }
}

/// Upstream addresses. Overridable so the tests can run against a fake server.
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub openalex: String,
    pub s2: String,
    pub arxiv_api: String,
    pub arxiv_web: String,
    pub crossref: String,
    pub google_news: String,
    pub hn: String,
    pub github: String,
    pub gitlab: String,
    pub zenodo: String,
    pub huggingface: String,
    pub osf: String,
    pub anthropic: String,
    pub zotero: String,
    pub zotero_local: String,
    /// Data for recognising text in other languages.
    pub ocr_data: String,
}

impl Endpoints {
    pub fn from_env() -> Self {
        let get = |k: &str, d: &str| {
            std::env::var(format!("PAPERCOW_{k}_URL")).unwrap_or_else(|_| d.to_string())
        };
        Self {
            openalex: get("OPENALEX", "https://api.openalex.org"),
            s2: get("S2", "https://api.semanticscholar.org"),
            arxiv_api: get("ARXIV_API", "https://export.arxiv.org"),
            arxiv_web: get("ARXIV_WEB", "https://arxiv.org"),
            crossref: get("CROSSREF", "https://api.crossref.org"),
            google_news: get("GOOGLE_NEWS", "https://news.google.com"),
            hn: get("HN", "https://hn.algolia.com"),
            github: get("GITHUB", "https://api.github.com"),
            gitlab: get("GITLAB", "https://gitlab.com"),
            zenodo: get("ZENODO", "https://zenodo.org"),
            huggingface: get("HF", "https://huggingface.co"),
            osf: get("OSF", "https://api.osf.io"),
            anthropic: get("ANTHROPIC", "https://api.anthropic.com"),
            zotero: get("ZOTERO", "https://api.zotero.org"),
            // 127.0.0.1, not localhost: Zotero listens on IPv4 only.
            zotero_local: get("ZOTERO_LOCAL", "http://127.0.0.1:23119/api"),
            ocr_data: get("OCR_DATA", "https://cdn.jsdelivr.net/npm/@tesseract.js-data"),
        }
    }
}
