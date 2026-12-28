pub mod arxiv;
pub mod crossref;
pub mod news;
pub mod openalex;
pub mod s2;
pub mod zotero;

use serde_json::Value;

/// String at a JSON pointer, or "".
pub fn s(v: &Value, ptr: &str) -> String {
    v.pointer(ptr).and_then(Value::as_str).unwrap_or("").to_string()
}

/// Titles arrive with HTML tags and entities in them.
pub fn plain(t: &str) -> String {
    static TAG: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"</?[a-zA-Z][^>]*>").unwrap());
    let t = TAG.replace_all(t, "");
    let t = t.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'")
        .replace("&nbsp;", " ").replace("&amp;", "&");
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Put an identifier in a URL path. DOIs keep their slashes: some services reject "%2F".
pub fn path_id(id: &str) -> String {
    urlencoding::encode(id).replace("%2F", "/").replace("%3A", ":")
}

#[cfg(test)]
mod tests {
    #[test]
    fn path_ids_stay_readable_but_safe() {
        assert_eq!(super::path_id("DOI:10.1145/3485498"), "DOI:10.1145/3485498");
        assert_eq!(super::path_id("10.1/a?b#c"), "10.1/a%3Fb%23c");
    }
}
