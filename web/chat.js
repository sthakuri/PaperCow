import { ic } from "./icons.js";
import { S, say, go } from "./app.js";
import { api, el, fill, pageChip, plural } from "./ui.js";
import { scanBar } from "./ocr.js";

const IDEAS = ["What problem does this paper solve, and how?", "How were the experiments run, and are the comparisons fair?", "What are the weakest points of the evaluation?", "What did the authors leave for future work?"];

export async function renderChat(box) {
  const id = S.id;
  const log = el("div", { class: "log" }), input = el("textarea", { rows: 1, placeholder: "Ask about this paper", "aria-label": "Your question" });
  const send = el("button", { class: "solid" }, ic("send", "Ask")), note = el("p", { class: "small soft" });
  const clear = el("button", { class: "text small", hidden: true, onclick: async () => { try { await api(`/papers/${id}/chat`, null, "DELETE"); go("chat"); } catch (e) { say(e.message, true); } } }, ic("trash", "Clear chat"));
  const form = el("form", { class: "ask" }, input, send);
  box.append(el("div", { class: "chat" }, el("div", { class: "row" }, el("h2", {}, "Chat with the paper"), clear), note, log, form));
  let d;
  try { d = await api(`/papers/${id}/chat`); } catch (e) { return fill(note, e.message); }
  note.textContent = d.ai ? `Answers come from ${d.model}. Quotes are checked against the PDF.` : "No AI model is set up, so you’ll get the best-matching passages. Add a model in Settings for real answers.";
  if (S.paper.text_chars < 500) {
    note.textContent = S.paper.has_pdf ? "This PDF has no readable text, so chat can’t work with it." : "Add the PDF to chat with this paper.";
    input.disabled = send.disabled = true;
    note.after(scanBar());
    return;
  }
  const down = () => { box.scrollTop = box.scrollHeight; };
  const add = (m) => { const n = el("div", { class: "msg " + m.role }); draw(n, m); log.append(n); return n; };
  if (d.messages.length) { d.messages.forEach(add); clear.hidden = false; down(); }
  else log.append(...IDEAS.map((q) => el("button", { class: "text", onclick: () => ask(q) }, q)));

  form.onsubmit = (e) => { e.preventDefault(); ask(input.value); };
  input.onkeydown = (e) => { if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); ask(input.value); } };

  async function ask(q) {
    q = q.trim();
    if (!q || send.disabled) return;
    if (!log.querySelector(".msg")) fill(log);
    input.value = "";
    send.disabled = true;
    add({ role: "user", text: q });
    const n = add({ role: "assistant", text: "" });
    n.append(el("p", { class: "soft" }, "Reading…"));
    down();
    let text = "", meta = null;
    try {
      const r = await fetch(`/api/papers/${id}/chat`, { method: "POST", headers: { "x-papercow": "1", "content-type": "application/json" }, body: JSON.stringify({ input: q }) });
      if (!r.headers.get("content-type")?.startsWith("text/event-stream")) {
        const j = await r.json();
        if (!r.ok) throw new Error(j.error);
        ({ text, meta } = j);
      } else {
        for await (const [kind, data] of events(r.body)) {
          if (kind === "fail") throw new Error(data);
          if (kind === "done") { meta = data; continue; }
          text += data;
          const stick = box.scrollHeight - box.scrollTop - box.clientHeight < 80;
          draw(n, { role: "assistant", text });
          if (stick) down();
        }
        if (!meta) throw new Error("The connection dropped before the answer was finished.");
      }
      draw(n, { role: "assistant", text, meta });
      clear.hidden = false;
    } catch (e) {
      n.append(el("p", { class: "nof", role: "alert" }, e.message));
      if (!text) n.firstChild.remove();
      input.value ||= q;
    }
    send.disabled = false;
    if (box.contains(form)) { down(); input.focus(); }
  }
}

export async function* events(body) {
  const rd = body.pipeThrough(new TextDecoderStream()).getReader();
  let buf = "";
  for (;;) {
    const { done, value } = await rd.read();
    if (done) return;
    buf += value;
    for (let i; (i = buf.indexOf("\n\n")) >= 0; buf = buf.slice(i + 2)) {
      const e = {};
      for (const l of buf.slice(0, i).split("\n")) { const c = l.indexOf(":"); if (c > 0) e[l.slice(0, c)] = l.slice(c + 1).trim(); }
      if (e.event) yield [e.event, JSON.parse(e.data)];
    }
  }
}

export { draw as drawAnswer };
function draw(n, { role, text, meta }) {
  if (role === "user") return fill(n, text);
  fill(n, markdown(text));
  if (!meta) return;
  if (meta.passages) n.append(...meta.passages.map((p) => el("div", {}, pageChip(p.page, p.text), el("blockquote", {}, p.text))));
  if (meta.problem) n.append(el("p", { class: "nof" }, meta.problem));
  const q = meta.quotes || [], bad = q.filter((x) => !x.page);
  if (bad.length) n.append(el("div", { class: "warn small" }, el("p", {}, `${bad.length === 1 ? "This quote is" : "These quotes are"} not in the paper word for word. Check before using:`), bad.map((b) => el("p", {}, `“${b.quote}”`))));
  else if (q.length) n.append(el("p", { class: "small soft" }, `${plural(q.length, "quote")} checked against the PDF: ${q.length === 1 ? "it matches" : "all match"}.`));
  if (meta.whole === false) n.append(el("p", { class: "small soft" }, "The paper is longer than the model’s text limit, so this answer used the best-matching parts."));
}

/** Small, safe Markdown: headings, lists, bold, code, and [p. 4] page links.
 *  With `cite`, citations of several papers such as [P1, p. 4; P2, p. 7] become links too. */
export function markdown(t, cite) {
  const inline = (x) => inlineMd(x, cite);
  const out = [];
  let list = null, para = [];
  const flush = () => { if (para.length) out.push(el("p", {}, inline(para.join(" ")))); para = []; };
  let table = null;
  const cells = (l) => l.trim().replace(/^\||\|$/g, "").split("|").map((c) => c.trim());
  for (const line of t.split("\n")) {
    if (/^\s*\|.*\|\s*$/.test(line)) {
      flush();
      list = null;
      if (/^\s*\|[\s:|-]+\|\s*$/.test(line)) continue; // the line under the header
      if (!table) out.push(el("div", { class: "tbl" }, (table = el("table", {}))));
      const head = !table.rows.length;
      table.append(el("tr", {}, cells(line).map((c) => el(head ? "th" : "td", {}, inline(c)))));
      continue;
    }
    table = null;
    const h = line.match(/^#{1,4}\s+(.*)/), b = line.match(/^\s*(?:[-*•]|(\d+)[.)])\s+(.*)/);
    if (b) {
      flush();
      const tag = b[1] ? "OL" : "UL";
      if (list?.tagName !== tag) out.push((list = el(tag.toLowerCase(), b[1] ? { start: b[1] } : {})));
      list.append(el("li", {}, inline(b[2])));
      continue;
    }
    if (!line.trim()) { flush(); continue; }
    if (list && /^\s{2,}/.test(line) && !para.length) { list.lastChild.append(" ", ...inline(line.trim())); continue; }
    list = null;
    if (h) { flush(); out.push(el("h3", {}, inline(h[1]))); } else para.push(line.trim());
  }
  flush();
  return out;
}
function inlineMd(t, cite) {
  const out = [], re = /\*\*(.+?)\*\*|`([^`]+)`|\[(pp?\.\s*\d+[^\]]*)\]|\[(P\d+\b[^\]]*)\]/g;
  let at = 0;
  for (const m of t.matchAll(re)) {
    out.push(t.slice(at, m.index));
    if (m[1]) out.push(el("strong", {}, inlineMd(m[1], cite)));
    else if (m[2]) out.push(el("code", {}, m[2]));
    else if (m[3]) out.push(...[...m[3].matchAll(/\d+/g)].flatMap((x, i) => [i > 0 && " ", pageChip(+x[0])]).filter(Boolean));
    else if (!cite) out.push(m[0]);
    else {
      // "P1, p. 4; P2, pp. 7–8" -> one link per paper and page
      const parts = m[4].split(/;\s*/).map((p) => p.match(/^P(\d+)\b(?:[,:]?\s*pp?\.\s*([\d\s,–-]+))?/)).filter(Boolean);
      const chips = parts.flatMap((p) => { const pages = (p[2] || "").match(/\d+/g) || [null]; return pages.map((pg) => cite("P" + p[1], pg && +pg)); }).filter(Boolean);
      out.push(...(chips.length ? chips.flatMap((c, i) => [i > 0 && " ", c]).filter(Boolean) : [m[0]]));
    }
    at = m.index + m[0].length;
  }
  out.push(t.slice(at));
  return out.filter((x) => x !== "");
}
