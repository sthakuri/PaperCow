//! Talks to the AI provider: Claude, or anything with an OpenAI-style API.

use crate::{App, config::{Provider, Settings}};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::mpsc;

/// `paper` is kept apart from the instructions so Claude can cache it between questions.
pub struct Prompt {
    pub rules: String,
    pub paper: String,
    pub messages: Vec<(String, String)>,
    /// A PNG in base64 that goes with the last message. Only sent to Claude.
    pub image: Option<String>,
}

fn request(app: &App, s: &Settings, p: &Prompt, schema: Option<&Value>, stream: bool) -> Result<reqwest::RequestBuilder> {
    if !s.ai_ready() { bail!("Set up an AI model in Settings first") }
    let mut msgs: Vec<Value> = p.messages.iter().map(|(r, t)| json!({"role": r, "content": t})).collect();
    Ok(if s.provider == Provider::Anthropic {
        if let (Some(png), Some(last)) = (&p.image, msgs.last_mut()) {
            last["content"] = json!([{"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": png}}, {"type": "text", "text": last["content"]}]);
        }
        let mut body = json!({
            "model": s.model, "max_tokens": 16000, "stream": stream, "messages": msgs,
            "system": [{"type": "text", "text": p.rules},
                       {"type": "text", "text": p.paper, "cache_control": {"type": "ephemeral"}}],
        });
        if let Some(sc) = schema { body["output_config"] = json!({"format": {"type": "json_schema", "schema": sc}}) }
        app.http.client.post(format!("{}/v1/messages", app.eps.anthropic))
            .bearer_auth(&s.anthropic_key).header("anthropic-version", "2026-10-21").json(&body)
    } else {
        let mut all = vec![json!({"role": "system", "content": format!("{}\n\n{}", p.rules, p.paper)})];
        all.extend(msgs);
        let mut body = json!({"model": s.model, "messages": all, "stream": stream});
        if let Some(sc) = schema {
            body["response_format"] = json!({"type": "json_schema", "json_schema": {"name": "result", "strict": true, "schema": sc}});
        }
        let mut r = app.http.client.post(format!("{}/chat/completions", s.openai_base.trim_end_matches('/'))).json(&body);
        if !s.openai_key.is_empty() { r = r.bearer_auth(&s.openai_key) }
        r
    }.timeout(Duration::from_secs(600)))
}

async fn send(r: reqwest::RequestBuilder) -> Result<reqwest::Response> {
    let resp = r.send().await.map_err(|e| if e.is_connect() { anyhow!("Could not reach the AI server. Is it running, and is the address in Settings right?") } else { anyhow!("The AI request failed: {}", e.without_url()) })?;
    if resp.status().is_success() { return Ok(resp) }
    let st = resp.status();
    let body: Value = resp.json().await.unwrap_or_default();
    let msg = body.pointer("/error/message").or(body.get("error")).and_then(Value::as_str).unwrap_or("no details given");
    if st == 401 { bail!("The AI provider did not accept your key. Check it in Settings.") }
    bail!("The AI provider answered {st}: {msg}")
}

fn stop_problem(reason: &str) -> Option<&'static str> {
    match reason {
        "refusal" | "content_filter" => Some("The model declined to answer this."),
        "max_tokens" | "length" => Some("The answer was cut off because it got too long."),
        "model_context_window_exceeded" => Some("The paper is too long for this model. Lower the text limit in Settings."),
        "schema_enforcement_failed" => Some("The model could not produce a readable result. Try again."),
        _ => None,
    }
}

/// One complete answer as JSON that follows `schema`.
pub async fn json(app: &App, p: &Prompt, schema: &Value) -> Result<Value> {
    let s = app.settings();
    let v: Value = send(request(app, &s, p, Some(schema), false)?).await?.json().await?;
    let (text, stop) = if s.provider == Provider::Anthropic {
        (v["content"].as_array().into_iter().flatten().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<String>(), v["stop_reason"].as_str())
    } else {
        (v.pointer("/choices/0/message/content").and_then(Value::as_str).unwrap_or("").to_string(), v.pointer("/choices/0/finish_reason").and_then(Value::as_str))
    };
    if let Some(m) = stop.and_then(stop_problem) { bail!(m) }
    // Small local models like to wrap JSON in a code fence.
    let body = match (text.find('{'), text.rfind('}')) { (Some(a), Some(b)) if a < b => &text[a..=b], _ => &text };
    serde_json::from_str(body).map_err(|_| anyhow!("The model did not return a readable result. Try again, or use a stronger model."))
}

/// Stream an answer piece by piece. The task stops when the receiver goes away.
pub async fn stream(app: &App, p: &Prompt) -> Result<mpsc::Receiver<Result<String>>> {
    let s = app.settings();
    let claude = s.provider == Provider::Anthropic;
    let mut resp = send(request(app, &s, p, None, true)?).await?;
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        let mut buf: Vec<u8> = vec![];
        loop {
            let chunk = match resp.chunk().await {
                Ok(Some(c)) => c,
                Ok(None) => break,
                Err(_) => { let _ = tx.send(Err(anyhow!("The connection to the AI provider dropped."))).await; break }
            };
            buf.extend_from_slice(&chunk);
            // Only whole lines are decoded, so multi-byte characters never get cut.
            while let Some(i) = buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buf.drain(..=i).collect();
                let line = String::from_utf8_lossy(&line);
                let Some(data) = line.trim().strip_prefix("data:") else { continue };
                let Ok(v) = serde_json::from_str::<Value>(data.trim()) else { continue };
                for out in read_event(&v, claude) {
                    if tx.send(out).await.is_err() { return }
                }
            }
        }
    });
    Ok(rx)
}

fn read_event(v: &Value, claude: bool) -> Vec<Result<String>> {
    if let Some(e) = v.pointer("/error/message").and_then(Value::as_str) { return vec![Err(anyhow!("The AI provider reported: {e}"))] }
    let (text, stop) = if claude {
        (v.pointer("/delta/text"), v.pointer("/delta/stop_reason"))
    } else {
        (v.pointer("/choices/0/delta/content"), v.pointer("/choices/0/finish_reason"))
    };
    let mut out = vec![];
    if let Some(t) = text.and_then(Value::as_str).filter(|t| !t.is_empty()) { out.push(Ok(t.to_string())) }
    if let Some(m) = stop.and_then(Value::as_str).and_then(stop_problem) { out.push(Err(anyhow!(m))) }
    out
}
