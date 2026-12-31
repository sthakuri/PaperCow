// Juggling papers: the tabs of the open ones, a quick switcher, and a second paper beside the first.
import { ic } from "./icons.js";
import { S, SIDE, say, go, narrow, openPaper, choose, library } from "./app.js";
import { api, el, fill, openKey } from "./ui.js";

const $ = (id) => document.getElementById(id);
const read = (k, or) => { try { return JSON.parse(localStorage[k]) ?? or; } catch { return or; } };
const write = (k, v) => { try { localStorage[k] = JSON.stringify(v); } catch { /* private mode */ } };

// ---- where the user was in each paper: page, zoom and panel. Kept after its tab is closed. ----
export const place = (id) => read("place:" + id, null);
export const setPlace = (id, more) => write("place:" + id, { ...place(id), ...more });

// ---- open papers, as {id, title, by, used} ----
let open = read("tabs", []), second = 0, frame = null;
const closed = [];
const keep = () => { write("tabs", open); draw(); };
const byline = (w) => [w.authors[0]?.name.split(" ").at(-1), w.year].filter(Boolean).join(" ");

/** A paper is showing, so it has a tab. */
export function seen(p, beside = false) {
  const t = { id: p.id, title: p.work.title || "Untitled", by: byline(p.work), used: Date.now() }, i = open.findIndex((x) => x.id === p.id);
  if (i < 0) open.push(t); else open[i] = beside ? { ...t, used: open[i].used } : t;
  keep();
  if (beside) drawBeside(t.title);
}
/** Forget what is no longer in the library. Its number may be given to another paper. */
export function prune(ids) {
  const here = new Set(ids);
  try { for (const k of Object.keys(localStorage)) if (k.startsWith("place:") && !here.has(+k.slice(6))) delete localStorage[k]; } catch { /* private mode */ }
  if (second && !here.has(second)) alone();
  for (let i = closed.length; i--;) if (!here.has(closed[i])) closed.splice(i, 1);
  if (open.some((t) => !here.has(t.id))) { open = open.filter((t) => here.has(t.id)); keep(); }
}
export const visit = (id) => { if (S.id !== id) location.hash = "#paper=" + id; };

function close(id) {
  const i = open.findIndex((t) => t.id === id);
  if (i < 0) return;
  open.splice(i, 1);
  closed.push(id);
  if (second === id) alone();
  keep();
  if (S.id !== id) return;
  const next = open[i] || open[i - 1];
  if (next) visit(next.id); else { alone(); location.hash = ""; }
}
function step(by) {
  if (!open.length) return;
  const i = open.findIndex((t) => t.id === S.id);
  visit(open[i < 0 ? 0 : (i + by + open.length) % open.length].id);
}

export function draw() {
  const bar = $("tabs");
  if (SIDE) return;
  bar.hidden = !open.length;
  fill(bar, el("div", { class: "strip" }, open.map((t) => el("div", { class: "tab", "data-on": String(t.id === S.id), "data-beside": String(t.id === second), onauxclick: (e) => { if (e.button === 1) { e.preventDefault(); close(t.id); } }, onmousedown: (e) => { if (e.button === 1) e.preventDefault(); } },
    el("button", { class: "name", title: t.by ? `${t.title} (${t.by})` : t.title, "aria-current": t.id === S.id ? "page" : null, onclick: () => visit(t.id) }, t.title),
    el("button", { class: "x", "aria-label": "Close " + t.title, onclick: () => close(t.id) }, ic("close", "Close"))))),
  el("button", { class: "more", "data-tip": "Switch to or open a paper (Ctrl+K)", onclick: () => switcher() }, ic("plus", "Switch to or open a paper")));
  bar.querySelector("[data-on=true]")?.scrollIntoView({ block: "nearest", inline: "nearest" });
}

// ---- the switcher ----
const plain = (s) => s.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase();
/** Pick a paper by a few letters. `beside` opens it next to the one showing. */
export async function switcher(beside = false) {
  const d = $("dlg");
  if (d.open) return;
  const q = el("input", { type: "search", autocomplete: "off", spellcheck: "false", placeholder: "Title or author, or a DOI, arXiv ID or link", "aria-label": "Find a paper", role: "combobox", "aria-expanded": "true", "aria-controls": "found" });
  const list = el("div", { id: "found", class: "found", role: "listbox", "aria-label": "Papers" });
  let papers = [], rows = [], at = 0;
  const pick = (r, side) => { d.close(); r.id ? (side ? openBeside(r.id) : visit(r.id)) : side ? lookBeside(r.input) : openPaper(r.input); };
  function find() {
    const words = plain(q.value).split(/\s+/).filter(Boolean), fits = (r) => words.every((w) => r.key.includes(w)), tabs = new Map(open.map((t) => [t.id, t]));
    const all = papers.filter(fits).filter((r) => !(beside && r.id === S.id));
    // The paper used last comes first, so that Ctrl+K and Enter goes back and forth between two.
    const mine = all.filter((r) => tabs.has(r.id)).sort((a, b) => (a.id === S.id) - (b.id === S.id) || tabs.get(b.id).used - tabs.get(a.id).used), rest = all.filter((r) => !tabs.has(r.id));
    const text = q.value.trim(), look = text && { input: text, title: `Look up “${text}”`, by: "online" };
    rows = [...mine, ...rest.slice(0, 40), ...(look ? [look] : [])];
    // What is clearly an address or an ID is meant to be looked up.
    at = look && !all.length ? rows.length - 1 : 0;
    fill(list, mine.length > 0 && el("p", { class: "small soft", role: "presentation" }, "Open"), mine.map(row),
      rest.length > 0 && el("p", { class: "small soft", role: "presentation" }, "In your library"), rest.slice(0, 40).map((r, i) => row(r, mine.length + i)),
      rest.length > 40 && el("p", { class: "small soft", role: "presentation" }, `${rest.length - 40} more. Type to narrow them down.`), look && row(look, rows.length - 1));
    mark();
  }
  const row = (r, i) => el("div", { class: "hitRow" }, el("button", { type: "button", id: "found" + i, role: "option", tabindex: "-1", onclick: (e) => pick(r, beside || e.ctrlKey) }, el("span", { class: "t" }, r.title), el("span", { class: "small soft" }, r.id === S.id ? "showing now" : r.by)),
    !beside && S.id > 0 && r.id !== S.id && el("button", { type: "button", tabindex: "-1", class: "text", onclick: () => pick(r, true) }, ic("columns", "Open beside this paper")));
  function mark() {
    rows.forEach((_, i) => $("found" + i).setAttribute("aria-selected", String(i === at)));
    if (rows.length) { q.setAttribute("aria-activedescendant", "found" + at); $("found" + at).scrollIntoView({ block: "nearest" }); }
  }
  q.oninput = find;
  q.onkeydown = (e) => {
    const by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (by && rows.length) { e.preventDefault(); at = (at + by + rows.length) % rows.length; mark(); }
    if (e.key === "Enter") { e.preventDefault(); if (rows[at]) pick(rows[at], beside || e.ctrlKey); }
  };
  fill(d, el("h2", {}, beside ? "Which paper beside this one?" : "Go to a paper"), q, list,
    el("div", { class: "end" }, !beside && open.length > 1 && el("button", { class: "btn", onclick: () => { d.close(); open.forEach((t) => closed.push(t.id)); open = []; alone(); keep(); S.id ? (location.hash = "") : library(); } }, "Close all tabs"),
      el("button", { class: "btn", onclick: () => d.close() }, "Cancel")));
  const make = (id, w) => ({ id, title: w.title || "Untitled", by: byline(w), key: plain([w.title, w.year, w.venue, w.doi, ...w.authors.map((a) => a.name)].join(" ")) });
  papers = open.map((t) => ({ ...t, key: plain(t.title + " " + t.by) }));
  find();
  d.showModal();
  q.focus();
  try {
    const l = await api("/library");
    if (l.notice) say(l.notice, true);
    papers = l.papers.map((p) => make(p.id, p.work));
    if (d.open && q.isConnected) { const was = at; find(); if (was < rows.length) { at = was && rows.length > 1 && !q.value ? was : at; mark(); } }
  } catch (e) { say(e.message, true); }
}

// ---- two papers side by side. The second is PaperCow itself in a frame, so everything works there too. ----
export function openBeside(id) {
  if (!S.id) return visit(id);
  flushBeside();
  frame?.remove();
  second = id;
  frame = el("iframe", { src: "/?side#paper=" + id, title: "Second paper", allow: "clipboard-write" });
  $("second").append(frame);
  $("second").hidden = $("grip2").hidden = false;
  document.body.classList.add("split");
  document.body.classList.remove("peek");
  if (narrow()) go("paper");
  drawBeside(open.find((t) => t.id === id)?.title || "Opening…");
  $("split").setAttribute("aria-pressed", "true");
  draw();
}
async function lookBeside(input) {
  say("Looking up the paper and fetching its PDF…");
  try {
    const r = await api("/open", { input });
    say("");
    r.choices ? choose(r.choices, (w) => lookBeside(openKey(w))) : openBeside(r.paper.id);
  } catch (e) { say(e.message, true); }
}
const flushBeside = () => { try { frame?.contentWindow.papercow?.flush(); } catch { /* still loading */ } };
export function alone() {
  if (!second) return;
  flushBeside();
  frame.remove();
  frame = null;
  second = 0;
  $("second").hidden = $("grip2").hidden = true;
  document.body.classList.remove("split", "peek");
  $("split").setAttribute("aria-pressed", "false");
  if (S.id && !narrow() && S.tab !== "paper") go(S.tab);
  draw();
}
function swap() {
  const a = S.id, b = second;
  if (a === b) return;
  window.papercow.flush();
  openBeside(a);
  visit(b);
}
function drawBeside(title) {
  fill($("secondBar"), el("strong", { title }, title), el("button", { class: "btn", onclick: () => switcher(true) }, ic("stack", "Another paper here")),
    el("button", { class: "btn", onclick: swap }, ic("swap", "Swap the two papers")), el("button", { class: "btn", onclick: alone }, ic("close", "Close this side")));
}

export function wire() {
  if (SIDE) return;
  $("split").onclick = () => (second ? alone() : switcher(true));
  $("switch").onclick = () => switcher();
  const grip = $("grip2");
  let share = read("share", 0.5);
  const set = (v) => { share = Math.max(0.2, Math.min(0.8, v)); $("desk").style.setProperty("--share", share); write("share", share); };
  set(share);
  grip.onpointerdown = (e) => {
    grip.setPointerCapture(e.pointerId);
    document.body.classList.add("sizing"); // the frame would take the pointer
    grip.onpointermove = (m) => {
      const a = $("reader").getBoundingClientRect(), b = $("second").getBoundingClientRect();
      set(narrow() ? (b.bottom - m.clientY) / (b.bottom - a.top) : (b.right - m.clientX) / (b.right - a.left));
    };
  };
  grip.onpointerup = grip.onpointercancel = () => { grip.onpointermove = null; document.body.classList.remove("sizing"); };
  grip.onkeydown = (e) => { const v = { ArrowLeft: 0.04, ArrowUp: 0.04, ArrowRight: -0.04, ArrowDown: -0.04 }[e.key]; if (v) { e.preventDefault(); set(share + v); } };
  addEventListener("keydown", (e) => {
    if (!isShortcut(e)) return;
    e.preventDefault();
    if ($("dlg").open) return;
    const k = e.key.toLowerCase();
    if (k === "k") switcher();
    else if (k === "tab") step(e.shiftKey ? -1 : 1);
    else if (k === "w") close(S.id);
    else if (k === "t") { while (closed.length) { const id = closed.pop(); if (!open.some((t) => t.id === id)) return visit(id); } }
    else { const t = open[k - 1]; if (t) visit(t.id); }
  });
  draw();
}
/** Ctrl+K, Ctrl+Tab, Alt+1 to 9, and in the Windows app also Ctrl+W and Ctrl+Shift+T, which a browser keeps for itself. */
export function isShortcut(e) {
  const k = e.key.toLowerCase(), ctrl = (e.ctrlKey || e.metaKey) && !e.altKey, app = !!(SIDE ? parent : window).ipc;
  return (ctrl && !e.shiftKey && k === "k") || (e.ctrlKey && !e.altKey && k === "tab") || (e.altKey && !e.ctrlKey && !e.shiftKey && /^[1-9]$/.test(k)) || (app && ctrl && ((!e.shiftKey && k === "w") || (e.shiftKey && k === "t")));
}
