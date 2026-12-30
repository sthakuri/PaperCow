import { api, el, fill } from "./ui.js";
import { restoreButton } from "./backup.js";

export async function openSettings(d, done) {
  let s;
  try { s = await api("/settings"); } catch (e) { fill(d, el("p", {}, e.message), el("button", { class: "btn", onclick: () => d.close() }, "Close")); return d.showModal(); }
  const link = (u, t) => el("a", { href: u, target: "_blank", rel: "noopener noreferrer" }, t);
  const key = (k) => el("input", { type: "password", autocomplete: "off", name: k, placeholder: s.has[k] ? "Saved. Type to replace, or a space to remove." : "Not set" });
  const z = s.zotero;
  const f = { openalex_key: key("openalex_key"), s2_key: key("s2_key"), anthropic_key: key("anthropic_key"), openai_key: key("openai_key"), zotero_key: key("zotero_key") };
  if (z.has_key) f.zotero_key.placeholder = "Saved. Type to replace, or a space to remove.";
  const provider = el("select", {}, [["none", "None: show matching passages only"], ["anthropic", "Claude (Anthropic)"], ["openai", "OpenAI-style server, such as Ollama"]].map(([v, t]) => el("option", { value: v, selected: v === s.provider }, t)));
  const model = el("input", { value: s.model }), base = el("input", { value: s.openai_base, placeholder: "https://api.openai.com/v1" });
  const limit = el("input", { type: "number", min: 0, step: 1000, value: s.context_chars || "", placeholder: "Automatic" });
  const row = (t, i, ...help) => el("label", { class: "f" }, t, i, help.length > 0 && el("span", { class: "small soft" }, help));
  const claude = row("Anthropic API key", f.anthropic_key, "Create one in the ", link("https://platform.claude.com/", "Claude Console"), ". It is billed separately from a Claude subscription.");
  const srv = row("Server address", base, "For Ollama on this computer: http://localhost:11434/v1");
  const okey = row("Server API key", f.openai_key, "Leave empty for Ollama.");
  const mrow = row("Model", model), lrow = row("Longest text to send, in characters", limit, "Longer papers are cut down to the best-matching parts.");
  const zmode = el("select", {}, [["", "Not connected"], ["local", "Zotero app on this computer"], ["web", "Zotero web library (zotero.org)"]].map(([v, t]) => el("option", { value: v, selected: v === z.mode }, t)));
  const zuser = el("input", { value: z.user, inputmode: "numeric", autocomplete: "off" });
  const zlocal = el("p", { class: "small soft" }, "Needs Zotero 7, open, with “Allow other applications on this computer to communicate with Zotero” turned on in Zotero’s Settings, under Advanced. Nothing leaves this computer.");
  const zuserRow = row("Zotero user ID", zuser, "Shown as “Your user ID” on ", link("https://www.zotero.org/settings/keys", "zotero.org/settings/keys"), ".");
  const zkeyRow = row("Zotero API key", f.zotero_key, "Create one on the same page. It only needs to read your library.");
  const zsync = () => { zlocal.hidden = zmode.value !== "local"; zuserRow.hidden = zkeyRow.hidden = zmode.value !== "web"; };
  zmode.onchange = zsync;
  zsync();
  const sync = () => {
    const p = provider.value;
    claude.hidden = p !== "anthropic";
    srv.hidden = okey.hidden = p !== "openai";
    mrow.hidden = lrow.hidden = p === "none";
    model.placeholder = p === "anthropic" ? s.default_claude_model : "The name your server uses";
  };
  provider.onchange = () => { model.value = ""; sync(); };
  sync();
  const bib = el("input", { value: s.bib_file, autocomplete: "off", spellcheck: "false", placeholder: s.data_dir.includes("\\") ? "C:\\Users\\me\\thesis\\library.bib" : "/home/me/thesis/library.bib" });
  const auto = el("input", { type: "checkbox", checked: s.auto_check });
  const err = el("p", { class: "nof", role: "alert" });
  fill(d, el("h2", {}, "Settings"), el("form", { onsubmit: async (e) => {
    e.preventDefault();
    const body = { provider: provider.value, model: model.value, openai_base: base.value, context_chars: +limit.value || 0, zotero_mode: zmode.value, zotero_user: zuser.value, bib_file: bib.value, auto_check: auto.checked };
    for (const [k, i] of Object.entries(f)) if (i.value) body[k] = i.value; // untouched keys stay as they are
    try { await api("/settings", body); d.close(); done(); } catch (x) { err.textContent = x.message; }
  } },
  el("fieldset", {}, el("legend", {}, "AI for chat and method"), row("Provider", provider), claude, srv, okey, mrow, lrow,
    el("p", { class: "small soft" }, "With a cloud provider, the paper’s text is sent to that provider when you chat or use Read with AI.")),
  el("fieldset", {}, el("legend", {}, "Paper data"),
    row("OpenAlex key", f.openalex_key, "Free, and gives ten times more lookups a day. Get it at ", link("https://openalex.org/settings/api", "openalex.org"), "."),
    row("Semantic Scholar key", f.s2_key, s.s2_key_refused && el("strong", { class: "nof" }, "Semantic Scholar didn’t accept this key, so requests go without it. Paste a new key, or type a space to remove it. "), "Optional. Makes similar papers and citation quotes load more reliably. ", link("https://www.semanticscholar.org/product/api", "Request one"), ".")),
  el("fieldset", {}, el("legend", {}, "Zotero"), row("Connect to", zmode), zlocal, zuserRow, zkeyRow,
    el("p", { class: "small soft" }, "Then choose a collection in your library to bring its papers in.")),
  el("fieldset", {}, el("legend", {}, "Citations and new papers"),
    row("Keep this .bib file up to date", bib, s.bib_problem && el("strong", { class: "nof" }, s.bib_problem + " "), "The full path of a BibTeX file for LaTeX. PaperCow writes your whole library to it after every change. Leave empty to turn this off."),
    el("label", { class: "check" }, auto, "Look for new papers from what I follow, and for published versions of preprints, when PaperCow starts and twice a day")),
  el("fieldset", {}, el("legend", {}, "Backup"),
    el("p", { class: "small soft" }, "One file with your papers, PDFs, notes, chats, collections and reviews. API keys are left out. A big library takes a moment to prepare."),
    el("div", { class: "row" }, el("a", { class: "btn", href: "/api/backup", download: "" }, "Save a backup"), restoreButton("btn", s.restore_pending))),
  el("p", { class: "small soft" }, `Everything is stored in ${s.data_dir} on this computer.`), err,
  el("div", { class: "end" }, el("button", { type: "button", class: "btn", onclick: async () => { try { await api("/cache", null, "DELETE"); err.textContent = "Saved lookups cleared."; } catch (x) { err.textContent = x.message; } } }, "Clear saved lookups"),
    el("button", { type: "button", class: "btn", onclick: () => d.close() }, "Cancel"), el("button", { class: "solid" }, "Save settings"))));
  d.showModal();
}
