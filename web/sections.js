// Going from section to section: the buttons above the paper, the list of sections, and Alt with the arrow keys.
import { hidePop, popAt } from "./app.js";
import { el } from "./ui.js";

const $ = (id) => document.getElementById(id);
let list = [], now = -1;
const shown = () => !$("pop").hidden && $("pop").className === "toc";

/** The reader says which sections there are and which one is being read. */
export function sectionIs(all, i) {
  if (all === list && i === now) return;
  if (all !== list && shown()) hidePop();
  list = all;
  now = i;
  $("sections").hidden = !list.length;
  $("toc").querySelector(".now").textContent = list[now]?.title || "Sections";
  $("secPrev").disabled = now < 0;
  $("secNext").disabled = now >= list.length - 1;
  if (shown()) $("pop").querySelectorAll("button").forEach((b, k) => b.setAttribute("aria-current", String(k === now)));
}

export function wireSections(reader) {
  const toc = $("toc");
  toc.append(el("span", { class: "now", "aria-hidden": "true" }, "Sections"));
  const pick = (i) => { hidePop(); toc.focus({ preventScroll: true }); reader.goSection(i); };
  function open() {
    const r = toc.getBoundingClientRect();
    popAt(r.left, r.bottom - 8, "Sections", "toc", list.map((s, i) => el("button", { "aria-current": String(i === now), style: `--level:${Math.min(s.level, 4)}`, onclick: () => pick(i) },
      el("span", {}, s.title), el("span", { class: "small soft" }, el("span", { class: "sr" }, "page "), s.page))));
    const at = $("pop").children[Math.max(0, now)];
    at.scrollIntoView({ block: "center" });
    at.focus({ preventScroll: true });
  }
  // Pressing the button closes the list, as pressing anywhere outside does. The click after it must not open it again.
  let was = false;
  toc.onpointerdown = () => { was = shown(); };
  toc.onclick = () => { if (was || shown()) hidePop(); else open(); was = false; };
  $("secPrev").onclick = () => reader.stepSection(-1);
  $("secNext").onclick = () => reader.stepSection(1);
  $("pop").addEventListener("keydown", (e) => {
    if (!shown()) return;
    const all = [...$("pop").children], i = all.indexOf(document.activeElement);
    const to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: all.length - 1 }[e.key];
    if (e.key === "Escape") toc.focus({ preventScroll: true }); // the window closes the list
    if (to == null || e.altKey) return;
    e.preventDefault();
    all[Math.max(0, Math.min(all.length - 1, to))].focus();
  });
  addEventListener("keydown", (e) => {
    const by = { ArrowUp: -1, ArrowDown: 1 }[e.key];
    if (!by || !e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || !list.length || $("dlg").open || !$("reader").offsetParent || e.target.closest?.("input, textarea, select")) return;
    e.preventDefault();
    hidePop();
    reader.stepSection(by);
  });
}
