//! Explaining or translating a passage the user selected, with the paper as background.

use crate::{App, config::Provider, db::Paper, insight::{DATA_RULE, context}, llm::Prompt};
use anyhow::{Result, bail};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Ask {
    pub passage: String,
    pub page: usize,
    /// "explain" or "translate".
    pub mode: String,
    #[serde(default)]
    pub language: String,
    /// The selection as it looks on the page: a PNG in base64. Formulas often come out of a PDF garbled.
    #[serde(default)]
    pub image: String,
}

pub fn check(a: &Ask) -> Result<()> {
    if a.passage.trim().is_empty() { bail!("Select some text first") }
    if a.passage.len() > 12_000 { bail!("That is too much at once. Select a shorter passage.") }
    if !matches!(a.mode.as_str(), "explain" | "translate") { bail!("Unknown request") }
    if a.language.len() > 60 || a.language.chars().any(char::is_control) { bail!("Unknown language") }
    if a.mode == "translate" && a.language.trim().is_empty() { bail!("Choose a language to translate into") }
    if a.image.len() > 4_000_000 || !a.image.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)) { bail!("The picture of the passage could not be used") }
    Ok(())
}

/// The request, and whether the model gets the whole paper.
pub fn prompt(app: &App, p: &Paper, a: &Ask) -> Result<(Prompt, bool)> {
    let s = app.settings();
    let (text, whole) = context(app, p, &[&a.passage], s.context_chars)?;
    // Other servers may run models that can't see pictures.
    let image = (a.mode == "explain" && s.provider == Provider::Anthropic && !a.image.is_empty()).then(|| a.image.clone());
    let language = a.language.trim();
    let task = if a.mode == "translate" {
        format!("Translate the passage into {language}. Use the paper to pick the right sense of technical terms, and put the original term in brackets the first time if its translation is unusual. \
            Keep numbers, symbols, names and citation marks as they are. Give only the translation.")
    } else {
        format!("Explain the passage to a researcher from another field. Start with what it says in one or two plain sentences. Then explain the terms, symbols and steps they need, using how this paper defines them, \
            and why the passage matters in the paper. For a formula, go through its parts. Stay under 250 words unless it is long or dense.{}{}",
            if image.is_some() { " The picture shows the passage as printed. Trust it over the text where symbols differ." } else { " The text comes from a PDF, so formulas may be garbled. If you can't tell what one says, say so." },
            if language.is_empty() { String::new() } else { format!(" Answer in {language}.") })
    };
    let near = if whole { String::new() } else { p.pages.get(a.page.wrapping_sub(1)).map(|t| format!("\n\nThe page it is on:\n<page>\n{}\n</page>", t.chars().take(8_000).collect::<String>())).unwrap_or_default() };
    Ok((Prompt {
        rules: format!("You help a researcher read a paper. {DATA_RULE} The same goes for the passage they selected.\n\
            When you rely on another part of the paper, give the page like this: [p. 4]. Quote only words that are really there. If you add general knowledge that is not from the paper, say so. Write plainly."),
        paper: format!("<paper title=\"{}\">\n{text}</paper>", p.work.title.replace('"', "'")),
        messages: vec![("user".into(), format!("{task}\n\nThe passage, from page {}:\n<passage>\n{}\n</passage>{near}", a.page, a.passage.trim()))],
        image,
    }, whole))
}
