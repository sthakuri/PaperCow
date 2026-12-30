// The Terms panel: abbreviations and symbols with the page that explains them.
import { S, go, load } from "./app.js";
import { api, el, fill, norm, pageChip, plural } from "./ui.js";
import { noText } from "./ocr.js";

export function termsView(box) {
  box.append(el("h2", {}, "Abbreviations and symbols"));
  if (S.paper.text_chars < 500) return box.append(noText("Add the PDF to list its abbreviations and symbols."));
  load(box, "terms", "terms", (d) => {
    const q = el("input", { type: "search", placeholder: "Filter", "aria-label": "Filter abbreviations and symbols" }), out = el("div");
    const draw = () => {
      const k = norm(q.value), has = (...t) => norm(t.join(" ")).includes(k) || t[0].includes(q.value.trim());
      const abbr = d.abbreviations.filter((a) => has(a.short, a.long)), sym = d.symbols.filter((s) => has(s.symbol, s.meaning));
      fill(out, el("section", { class: "sec" }, el("h3", {}, "Abbreviations"), abbr.length
        ? el("dl", { class: "facts" }, abbr.flatMap((a) => [el("dt", { title: `Used ${plural(a.uses, "time")}` }, el("strong", {}, a.short)), el("dd", {}, a.long, " ", pageChip(a.page, a.quote))]))
        : el("p", { class: "soft" }, k ? "None match." : "No abbreviations are spelled out in this paper.")),
      el("section", { class: "sec stack" }, el("h3", {}, "Symbols"), sym.length
        ? el("dl", { class: "facts" }, sym.flatMap((s) => [el("dt", {}, el("strong", {}, s.symbol)), el("dd", {}, s.meaning, " ", s.page ? pageChip(s.page, s.quote) : el("span", { class: "small soft" }, s.quote ? "The quote given for this is not in the PDF, so check it." : "Not explained in the paper; worked out by the AI."))]))
        : el("p", { class: "soft" }, k ? "None match." : d.mode === "ai" ? "The AI found no symbols." : "None found by simple rules."),
      el("p", { class: "small soft" }, d.mode === "ai" ? `Listed by ${d.model}${d.whole === false ? ", from excerpts because the paper is long" : ""}. Pages come from quotes checked against the PDF.`
        : "Simple rules catch only wording such as “where n is the number of runs”. An AI model finds more."),
      d.ai ? button(d) : el("p", { class: "small soft" }, "Add an AI model in Settings to use one.")));
    };
    q.oninput = draw;
    if (d.abbreviations.length + d.symbols.length > 8) box.append(el("div", {}, q));
    box.append(out);
    draw();
  });
}

function button(d) {
  const err = el("p", { class: "nof", role: "alert" });
  const b = el("button", { class: d.mode === "ai" ? "btn" : "solid", onclick: async () => {
    const id = S.id, store = S.data;
    b.disabled = true;
    b.textContent = "Reading the paper…";
    try { store.terms = await api(`/papers/${id}/terms`, {}); if (S.id === id && S.tab === "terms") go("terms"); } catch (e) { b.disabled = false; b.textContent = "Try again"; err.textContent = e.message; }
  } }, d.mode === "ai" ? "Look again" : "Find symbols with AI");
  return el("div", {}, b, err);
}
