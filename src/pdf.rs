//! PDF text extraction, one string per page.

use anyhow::{Result, anyhow};

pub const MAX_PDF: usize = 100 * 1024 * 1024;

pub fn is_pdf(b: &[u8]) -> bool {
    b[..b.len().min(1024)].windows(5).any(|w| w == b"%PDF-")
}

/// Runs on a blocking thread; a damaged file must not take the server down.
pub async fn extract(bytes: Vec<u8>) -> Result<Vec<String>> {
    tokio::task::spawn_blocking(move || {
        std::panic::catch_unwind(move || -> Result<Vec<String>> {
            let doc = pdf_oxide::PdfDocument::from_bytes(bytes).map_err(|e| anyhow!("{e}"))?;
            let n = doc.page_count().map_err(|e| anyhow!("{e}"))?;
            Ok((0..n).map(|i| tidy(&doc.extract_text(i).unwrap_or_default())).collect())
        })
        .unwrap_or_else(|_| Err(anyhow!("the text could not be read")))
    })
    .await?
}

pub fn tidy(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for line in s.lines() {
        out.extend(line.trim_end().chars().filter(|c| !c.is_control() || *c == '\t'));
        out.push('\n');
    }
    out
}
