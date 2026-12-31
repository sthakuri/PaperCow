// Meta-analysis inside a systematic review: the numbers of each study, the pooled result and its plots.
import { ic } from "./icons.js";
import { say, flash, openPaper } from "./app.js";
import { api, el, fill, openKey, plural } from "./ui.js";

const dlg = () => document.getElementById("dlg");
const field = (label, input, hint) => el("label", { class: "f" }, label, input, hint && el("span", { class: "small soft" }, hint));
const select = (options, value, onchange) => { const s = el("select", { onchange: () => onchange(s.value) }, options.map(([v, t]) => el("option", { value: v, selected: v === value }, t))); return s; };

/** "1,234.5" and "−2" as numbers; undefined when empty, null when it can't be read. */
function number(t) {
  t = t.trim().replace(/[−–]/g, "-").replace(/\s/g, "");
  if (!t) return undefined;
  if (/^-?[1-9]\d{0,2}(,\d{3})+(\.\d+)?$/.test(t)) t = t.replaceAll(",", "");
  return /^-?(\d+\.?\d*|\.\d+)(e-?\d+)?$/i.test(t) ? +t : null;
}

export async function metaView(body, review, sub, here) {
  const base = `/reviews/${review}/meta`, home = `#review=${review},meta`;
  fill(body, el("p", { class: "soft", role: "status" }, "Loading…"));
  try {
    const all = await api(base), v = sub ? await api(`${base}/${sub}`) : null;
    if (!here()) return;
    v ? editor(all.measures, v) : overview(all);
  } catch (e) { if (here()) fill(body, el("p", { class: "warn" }, e.message), sub && el("a", { href: home }, "All meta-analyses")); }

  function overview({ analyses, measures }) {
    fill(body, el("p", {}, "Combine the results of the included studies into one estimate. Make one meta-analysis for each outcome."),
      el("button", { class: "solid", onclick: () => create(measures) }, "New meta-analysis"),
      analyses.length > 0 && el("ul", { class: "works" }, analyses.map((a) => el("li", {}, el("a", { class: "t", href: `${home},${a.id}` }, a.name),
        el("span", { class: "small soft" }, `${a.measure}, ${plural(a.studies, "study").replace("studys", "studies")}${a.text ? `: ${a.text}` : ""}`)))));
  }

  function create(measures) {
    const d = dlg(), name = el("input", { required: true, placeholder: "Mortality at 30 days" }), help = el("span", { class: "small soft" }), err = el("p", { class: "nof", role: "alert" });
    const explain = (id) => { help.textContent = measures.find((m) => m.id === id).help; };
    const kind = select(measures.map((m) => [m.id, m.name]), "RR", explain);
    explain("RR");
    fill(d, el("h2", {}, "New meta-analysis"), el("form", { onsubmit: async (e) => {
      e.preventDefault();
      try { const r = await api(base, { name: name.value, measure: kind.value }); d.close(); location.hash = `${home},${r.id}`; } catch (x) { err.textContent = x.message; }
    } }, field("Outcome", name), el("label", { class: "f" }, "What the studies report", kind, help), err,
      el("div", { class: "end" }, el("button", { type: "button", class: "btn", onclick: () => d.close() }, "Cancel"), el("button", { class: "solid" }, "Create"))));
    d.showModal();
  }

  function editor(measures, v) {
    const a = v.analysis, url = `${base}/${v.id}`;
    const now = () => measures.find((m) => m.id === a.measure);
    const setup = el("div", { class: "metaset" }), alerts = el("div"), table = el("div", { class: "tbl" }), out = el("div"), state = el("span", { class: "small soft", role: "status" });
    let rows = [], timer, last = 0, queue = Promise.resolve();

    /** Saves shortly after a change and shows the new results. Saves go one after the other, so the newest wins. */
    const save = (wait = 250) => {
      clearTimeout(timer);
      state.textContent = "Saving…";
      timer = setTimeout(() => {
        const me = ++last, data = JSON.parse(JSON.stringify(a));
        queue = queue.then(async () => {
          if (me !== last) return;
          try { const n = await api(url, data); if (me !== last) return; v = n; state.textContent = "Saved"; if (here()) results(); } catch (e) { state.textContent = "Not saved"; say(e.message, true); }
        });
      }, wait);
    };
    const text = (key, more = {}) => { const i = el("input", { value: a[key], ...more, oninput: () => { if (key === "name" && !i.value.trim()) return; a[key] = i.value; heads(); save(600); } }); return i; };

    const heads = () => table.querySelectorAll("th[data-g]").forEach((h) => { h.textContent = a[h.dataset.g].trim() || "Group " + h.dataset.g.slice(-1); });

    function drawSetup() {
      const m = now(), groups = m.fields.some((f) => f[2]);
      const tau = select([["REML", "Restricted maximum likelihood (REML)"], ["DL", "DerSimonian-Laird"]], a.tau, (x) => { a.tau = x; save(0); });
      const ci = select([["hk", "Hartung-Knapp"], ["wald", "Normal (Wald)"]], a.ci, (x) => { a.ci = x; save(0); });
      tau.disabled = ci.disabled = a.model !== "random";
      fill(setup, field("Outcome", text("name")), field("What the studies report", select(measures.map((x) => [x.id, x.name]), a.measure, (x) => { a.measure = x; drawSetup(); drawTable(); save(0); })),
        field("Model", select([["random", "Random effects: the effect varies between studies"], ["common", "Common effect: all studies share one effect"]], a.model, (x) => { a.model = x; drawSetup(); save(0); })),
        groups && field("Group 1", text("group1")), groups && field("Group 2", text("group2")),
        el("details", {}, el("summary", {}, "More settings"), el("div", { class: "metaset" },
          field("Variation between studies", tau), field("Confidence interval", ci, "Hartung-Knapp suits small numbers of studies better. It is used when there are at least three and they differ more than by chance."),
          m.effect && field("Left side of the plot means", text("left", { placeholder: "Favours intervention" })), m.effect && field("Right side of the plot means", text("right", { placeholder: "Favours control" })))),
        el("p", { class: "small soft wide" }, m.help));
    }

    function drawTable() {
      const m = now(), keys = m.fields.map((f) => f[0]), groups = m.fields.some((f) => f[2]);
      const top = groups && el("tr", {}, el("th", { colspan: 3 }), el("th", { colspan: m.fields.filter((f) => f[2] === 1).length, scope: "colgroup", "data-g": "group1" }), el("th", { colspan: m.fields.filter((f) => f[2] === 2).length, scope: "colgroup", "data-g": "group2" }), el("th", { colspan: 3 }));
      rows = a.rows.map((r, i) => {
        const cells = [];
        const cell = (col, value, set, more) => {
          const n = el("input", { value: value ?? "", autocomplete: "off", ...more, oninput: () => { set(n); save(500); }, onpaste: (e) => {
            const t = e.clipboardData.getData("text").replace(/\r/g, "").replace(/\n$/, "");
            if (!/[\t\n]/.test(t)) return;
            e.preventDefault();
            paste(i, col, t, keys);
          } });
          cells.push(n);
          return el("td", {}, n);
        };
        const who = r.label || `study ${i + 1}`;
        const work = r.item != null && v.works[r.item];
        const effect = el("td", { class: "eff" }), weight = el("td", { class: "num" }), remark = el("td", { colspan: keys.length + 6, class: "small" }), below = el("tr", { hidden: true }, remark);
        const use = el("input", { type: "checkbox", checked: !r.skip, "aria-label": "Use " + who, title: "Use this study in the pooled result", onchange: () => { r.skip = !use.checked; save(0); } });
        const tr = el("tr", {}, el("td", {}, use),
          cell(0, r.label, (n) => { r.label = n.value; }, { class: "lab", "aria-label": `Name of study ${i + 1}`, placeholder: "Smith 2020" }),
          cell(1, r.subgroup, (n) => { r.subgroup = n.value; }, { class: "sub", list: "subs", "aria-label": "Subgroup of " + who, placeholder: "–" }),
          m.fields.map(([k, label, g], c) => cell(c + 2, r.v[k], (n) => { const x = number(n.value); n.toggleAttribute("aria-invalid", x === null); if (x == null) delete r.v[k]; else r.v[k] = x; }, { class: "n", inputmode: "decimal", "aria-label": `${label}${g ? `, group ${g}` : ""}, ${who}` })),
          effect, weight, el("td", { class: "acts" }, work && el("button", { class: "text small", "data-tip": "Open: " + work.title, onclick: () => openPaper(openKey(work)) }, ic("go", "Open")),
            el("button", { class: "text small", "aria-label": "Remove " + who, onclick: () => remove(i) }, ic("close", "Remove from this table"))));
        return { tr, below, effect, weight, remark };
      });
      fill(table, el("table", { class: "meta" }, el("thead", {}, top, el("tr", {}, ["Use", "Study", "Subgroup", ...m.fields.map((f) => f[1]), "Effect (95% CI)", "Weight", ""].map((h) => el("th", { scope: "col" }, h)))),
        el("tbody", {}, rows.flatMap((r) => [r.tr, r.below]))), el("datalist", { id: "subs" }));
      heads();
      results();
    }

    function remove(i) {
      const [gone] = a.rows.splice(i, 1);
      drawTable();
      save(0);
      if (Object.keys(gone.v).length) { say(`Removed ${gone.label || "the study"}.`); const s = document.getElementById("status"); s.append(el("button", { class: "btn", onclick: () => { say(""); a.rows.splice(i, 0, gone); if (here()) drawTable(); save(0); } }, ic("undo", "Undo"))); }
    }
    /** Cells copied from a spreadsheet fill the table from here to the right and down. */
    function paste(row, col, t, keys) {
      let bad = 0;
      t.split("\n").slice(0, 500).forEach((line, i) => {
        const r = a.rows[row + i] ||= { item: null, label: "", subgroup: "", skip: false, v: {} };
        line.split("\t").forEach((x, j) => {
          const c = col + j;
          if (c === 0) r.label = x.trim(); else if (c === 1) r.subgroup = x.trim();
          else if (keys[c - 2]) { const n = number(x); if (n === null) bad++; if (n == null) delete r.v[keys[c - 2]]; else r.v[keys[c - 2]] = n; }
        });
      });
      drawTable();
      save(0);
      bad ? say(`${plural(bad, "pasted cell")} could not be read as ${bad === 1 ? "a number and was" : "numbers and were"} left empty. Use a point for decimals.`, true) : flash("Pasted");
    }
    const add = (r) => a.rows.push({ item: null, label: "", subgroup: "", skip: false, v: {}, ...r });

    function results() {
      const r = v.result;
      // The answer may be for a table that has changed since; the next one is on its way.
      if (v.analysis.rows.length === rows.length) rows.forEach((x, i) => {
        const s = r.studies.find((s) => s.row === i), notes = r.remarks.filter((n) => n.row === i);
        if (x.tr.querySelector("[aria-invalid]")) notes.push({ out: true, text: "The marked cell isn’t a number, so it isn’t used. Write decimals with a point, such as 4.5." });
        x.effect.textContent = s?.text || "";
        x.weight.textContent = s?.weight || "";
        x.below.hidden = !notes.length;
        x.remark.className = notes.some((n) => n.out) ? "nof small" : "small soft";
        x.remark.textContent = notes.map((n) => n.text).join(" ");
      });
      fill(document.getElementById("subs") || el("i"), [...new Set(a.rows.map((x) => x.subgroup).filter(Boolean))].map((s) => el("option", { value: s })));
      const missing = v.missing.filter((x) => !a.rows.some((y) => y.item === x.item));
      fill(alerts, missing.length > 0 && el("p", { class: "warn" }, `${missing.length === 1 ? "One included study isn’t" : `${missing.length} included studies aren’t`} in this table. `, el("button", { class: "text", onclick: () => { missing.forEach(add); drawTable(); save(0); } }, missing.length === 1 ? "Add it" : "Add them")),
        v.gone.length > 0 && el("p", { class: "warn" }, `No longer included in the review: ${v.gone.join("; ")}. Remove ${v.gone.length === 1 ? "it" : "them"} here too, or untick “Use”.`));
      if (!r.pool) return fill(out, el("p", { class: "soft" }, "Fill in the numbers of the studies to see the result."));
      const src = (f) => `/api${url}/${f}?t=${Date.now()}`, get = (f, t) => el("a", { class: "btn", href: `/api${url}/${f}${f.endsWith("svg") ? "?save=1" : ""}`, download: "" }, ic("download", t));
      const line = (g) => el("tr", {}, el("th", { scope: "row" }, g.name), el("td", {}, g.k), el("td", {}, g.text), el("td", {}, g.k > 1 ? g.p : "–"), el("td", {}, g.k > 1 ? `${g.i2.toFixed(0)}%` : "–"));
      const head = (...h) => el("thead", {}, el("tr", {}, h.map((x) => el("th", { scope: "col" }, x))));
      const many = r.pool.k > 1;
      // Pictures keep their place while the new one loads.
      const kept = (f, alt) => { const i = out.querySelector(`img[data-f="${f}"]`) || el("img", { class: "prisma", "data-f": f }); i.alt = alt; i.src = src(f); return i; };
      const open = new Set([...out.querySelectorAll("details[open]")].map((d) => d.dataset.k));
      fill(out, el("h2", {}, "Result"),
        many && [el("p", {}, el("span", { class: "big" }, r.pool.text)), el("p", { class: "soft" }, [`95% confidence interval, ${r.pool.k} studies`, r.people > 0 && plural(r.people, "participant"), r.null && r.pool.p].filter(Boolean).join(", ")),
          el("dl", { class: "facts" }, r.predict && [el("dt", { title: "Where the effect in a new, similar study would be expected to lie" }, "95% prediction interval"), el("dd", {}, r.predict)], el("dt", {}, "Heterogeneity"), el("dd", {}, r.spread))],
        r.notes.map((n) => el("p", { class: "warn small" }, n)),
        kept("forest.svg", `Forest plot. ${many ? "Pooled: " + r.pool.text : ""} The same numbers are in the table above.`),
        el("div", { class: "row" }, get("forest.svg", "Save forest plot (SVG)"), get("data.csv", "Save data (CSV)")),
        r.groups.length > 0 && el("section", { class: "sec" }, el("h3", {}, "Subgroups"), el("div", { class: "tbl" }, el("table", {}, head("Subgroup", "Studies", "Effect (95% CI)", "p", "I²"), el("tbody", {}, r.groups.map(line)))),
          el("p", {}, `Test for differences between subgroups: ${r.between}.`), el("p", { class: "small soft" }, "Compare subgroups with this test, not by whether one is significant and the other isn’t. Subgroups chosen after seeing the results are only a starting point for new questions.")),
        r.without.length > 0 && el("details", { "data-k": "without", open: open.has("without") }, el("summary", {}, "Does one study decide the result?"), el("p", { class: "small soft" }, "The pooled result with each study left out in turn."),
          el("div", { class: "tbl" }, el("table", {}, head("Without", "Effect (95% CI)", "p", "I²"), el("tbody", {}, r.without.map((w) => el("tr", {}, el("th", { scope: "row" }, w.label || "Unnamed study"), el("td", {}, w.text), el("td", {}, w.p), el("td", {}, w.i2))))))),
        r.pool.k > 2 && el("details", { "data-k": "funnel", open: open.has("funnel") }, el("summary", {}, "Are small studies different? (funnel plot)"),
          el("p", { class: "small soft" }, "Without bias, the dots should spread evenly around the line, wider towards the bottom. A gap on one side can mean that small studies with unwelcome results were never published, but it can also come from chance, or from real differences between small and large studies."),
          el("p", {}, r.egger ? `Egger’s test: ${r.egger}.` : "Egger’s test needs at least ten studies."),
          r.egger && ["OR", "RR", "RD", "SMD", "PR"].includes(a.measure) && el("p", { class: "small soft" }, "For this kind of result, the test can raise a false alarm, because the effect and its standard error are related."),
          kept("funnel.svg", "Funnel plot of effect against standard error"), el("div", { class: "row" }, get("funnel.svg", "Save funnel plot (SVG)"))),
        r.report && el("section", { class: "sec" }, el("h3", {}, "For your paper"), el("blockquote", {}, r.report), el("div", { class: "row" }, el("button", { class: "btn", onclick: async () => { try { await navigator.clipboard.writeText(r.report); flash("Copied"); } catch { say("Copying was blocked", true); } } }, ic("copy", "Copy"))),
          el("p", { class: "small soft" }, "Whether these studies are similar enough to pool is your judgement; the numbers can’t tell you.")));
    }

    const ask = () => {
      const d = dlg();
      fill(d, el("h2", {}, "Delete this meta-analysis?"), el("p", {}, `“${a.name}” and the numbers entered in it will be deleted. The studies stay in the review.`),
        el("div", { class: "end" }, el("button", { class: "btn", onclick: () => d.close() }, "Cancel"), el("button", { class: "solid", onclick: async () => { d.close(); clearTimeout(timer); last++; try { await api(url, null, "DELETE"); location.hash = home; } catch (e) { say(e.message, true); } } }, "Delete")));
      d.showModal();
    };
    fill(body, el("div", { class: "row" }, el("a", { href: home }, "All meta-analyses"), state, el("button", { class: "text", onclick: ask }, ic("trash", "Delete"))), setup, alerts, table,
      el("div", { class: "row" }, el("button", { class: "btn", onclick: () => { add({}); drawTable(); rows.at(-1).tr.querySelector(".lab").focus(); save(0); } }, ic("plus", "Add a study")), el("span", { class: "small soft" }, "You can paste several cells at once from a spreadsheet.")), out);
    drawSetup();
    drawTable();
  }
}
