// Icons for buttons and tabs, drawn for PaperCow on a 24 by 24 grid. The name of each button stays in the
// page for screen readers, and shows when it is pointed at, reached with the keyboard, or held with a finger.
import { svg, el, tip } from "./ui.js";

const circle = (x, y, r) => `M${x - r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0`;
const LENS = circle(10.5, 10.5, 6.5) + "M15.5 15.5L21 21";
const PATHS = {
  paper: "M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6",
  info: circle(12, 12, 9) + "M12 11v5.5M12 7.5h.01",
  note: "M5 4h14v10l-5 5H5zM14 19v-5h5M8 8h8M8 11.5h5",
  noteAdd: "M19 11V4H5v15h6M8 8h8M8 12h5M17.5 14v7M14 17.5h7",
  chat: "M4 5h16v11H11l-4 4v-4H4z",
  figure: "M4 4h16v16H4zM8 16v-4M12 16V8M16 16v-6",
  book: "M12 6c-2-1.5-5-2-8-2v14c3 0 6 .5 8 2 2-1.5 5-2 8-2V4c-3 0-6 .5-8 2zM12 6v14",
  flask: "M9 3h6M10 3v6L5 19a1.4 1.4 0 0 0 1.3 2h11.4a1.4 1.4 0 0 0 1.3-2L14 9V3M7.5 15h9",
  gauge: "M4.5 18.5a9 9 0 1 1 15 0M12 14l4-5M12 14h.01",
  shield: "M12 3l8 3v6c0 5-3.5 7.5-8 9-4.5-1.5-8-4-8-9V6zM8.5 12l2.5 2.5 4.5-5",
  list: "M9 6h11M9 12h11M9 18h11M4.5 6h.01M4.5 12h.01M4.5 18h.01",
  incoming: "M13 4h7v16h-7M3 12h11M10 8l4 4-4 4",
  quote: "M10 7H5v6h5zM10 13c0 2.5-1.5 4-4 4M19 7h-5v6h5zM19 13c0 2.5-1.5 4-4 4",
  overlap: circle(9, 12, 6) + circle(15, 12, 6),
  people: circle(9, 8, 3.5) + "M3 20c0-4 2.5-6 6-6s6 2 6 6M16 4.8a3.5 3.5 0 0 1 0 6.4M17.5 14.5c2.3.7 3.5 2.6 3.5 5.5",
  clock: circle(12, 12, 9) + "M12 7v5l3.5 2",
  news: "M4 5h13v14H6a2 2 0 0 1-2-2zM17 9h3v8a2 2 0 0 1-2 2h-1M7.5 9h6M7.5 12.5h6M7.5 16h6",
  pulse: "M3 12h4l3-8 4 16 3-8h4",
  left: "M15 5l-7 7 7 7", right: "M9 5l7 7-7 7", down: "M5 9l7 7 7-7",
  up: "M5 15l7-7 7 7", contents: "M4 6h16M8 12h12M8 18h12M4 12h.01M4 18h.01",
  halfDark: circle(12, 12, 9) + "M12 3v18M12 7.5h7.5M12 12h9M12 16.5h7.5",
  back: "M20 12H4M10 6l-6 6 6 6", go: "M4 12h16M14 6l6 6-6 6",
  zoomIn: LENS + "M10.5 7.5v6M7.5 10.5h6", zoomOut: LENS + "M7.5 10.5h6", search: LENS,
  fit: "M3 4v16M21 4v16M6.5 12h11M9.5 9l-3 3 3 3M14.5 9l3 3-3 3",
  expand: "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5", shrink: "M9 4v5H4M20 9h-5V4M15 20v-5h5M4 15h5v5",
  print: "M7 8V3h10v5M7 17H4V8h16v9h-3M7 14h10v7H7z",
  undo: "M8 5L4 9l4 4M4 9h10a5.5 5.5 0 0 1 0 11H9", refresh: "M20 12a8 8 0 1 1-2.5-5.8M20 3v5h-5",
  upload: "M12 16V4M7 9l5-5 5 5M4 16v4h16v-4", download: "M12 4v12M7 11l5 5 5-5M4 16v4h16v-4",
  sliders: "M4 7h9M17 7h3M4 17h3M11 17h9" + circle(15, 7, 2) + circle(9, 17, 2),
  select: "M4 5h10M4 10h6M4 15h4M17 8v12M14.5 8h5M14.5 20h5",
  highlight: "M13 18l-5-5 8-9 5 5zM8 13l-2 4 3 3 4-2M3 21h5",
  pencil: "M4 20l1-5L16 4l4 4L9 19zM14 6l4 4", eraser: "M8 20l-5-5L14 4l6 6-10 10zM9 9l6 6M8 20h12",
  copy: "M9 9h11v11H9zM15 9V4H4v11h5",
  bulb: "M9 18h6M10 21h4M9 15c-2-1.4-3-3-3-5a6 6 0 0 1 12 0c0 2-1 3.6-3 5z",
  globe: circle(12, 12, 9) + "M3 12h18M12 3c2.5 2.7 3.5 5.7 3.5 9s-1 6.3-3.5 9c-2.5-2.7-3.5-5.7-3.5-9s1-6.3 3.5-9",
  trash: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5",
  columns: "M4 4h16v16H4zM12 4v16M7 8.5h2M7 12h2M15 8.5h2M15 12h2",
  folder: "M3 6h6l2 2h10v11H3zM8 13.5h7M12.5 11l2.5 2.5-2.5 2.5", folderAdd: "M3 6h6l2 2h10v11H3zM12 11v5M9.5 13.5h5",
  tag: "M4 4h8l8.5 8.5-8 8L4 12zM8 8h.01",
  close: "M6 6l12 12M18 6L6 18", check: "M5 12l5 5 9-11", plus: "M12 5v14M5 12h14",
  map: circle(6, 7, 2.5) + circle(18, 6, 2.5) + circle(13, 18, 2.5) + "M8.5 6.8l7-.6M7.4 9.1l4.3 6.7M17.1 8.3l-3.1 7.4",
  bell: "M6 17v-6a6 6 0 0 1 12 0v6l2 1.5H4zM10 21.5h4",
  clipboard: "M9 5H6v16h12V5h-3M9 3h6v4H9zM9 14l2 2 4-4",
  swap: "M7 4L3 8l4 4M3 8h14M17 12l4 4-4 4M21 16H7", stack: "M4 8h12v12H4zM8 8V4h12v12h-4",
  out: "M14 4h6v6M20 4l-9 9M18 14v6H4V6h6", send: "M4 4l17 8-17 8 3-8zM7 12h14",
  table: "M4 5h16v14H4zM4 10h16M10 5v14", flow: "M8 3h8v5H8zM3 16h7v5H3zM14 16h7v5h-7zM12 8v4M6.5 16v-4h11v4",
  forest: "M12 3v18M5 7h9M9 5.5v3M9 12h10M15 10.5v3M7 17h8M11 15.5v3",
};

const draw = (name) => svg("svg", { class: "ic", viewBox: "0 0 24 24", "aria-hidden": "true" }, svg("path", { d: PATHS[name] }));
/** What goes inside a button or link in place of its words. */
export const ic = (name, label) => [draw(name), el("span", { class: "sr" }, label)];

/** Buttons written in index.html say which icon they take. */
for (const b of document.querySelectorAll("[data-ic]")) b.firstChild.replaceWith(...ic(b.dataset.ic, b.firstChild.data.trim()));

// ---- the names ----
const faceOf = (t) => { const f = t.closest?.("button, a, label"); return f?.querySelector(":scope > .ic") ? f : null; };
let timer = 0, over = null, held = false;
function name(f) {
  // A tab or button that shows its own words as well needs no more than what they leave out.
  const text = f.dataset.tip || f.querySelector(":scope > .sr")?.textContent;
  if (!text || !f.isConnected) return;
  const r = f.getBoundingClientRect(), beside = f.parentElement.id === "rail" && f.parentElement.scrollHeight > 2 * f.parentElement.clientWidth;
  tip(beside ? { clientX: r.right - 6, clientY: r.top - 8 } : { clientX: r.left - 12, clientY: r.bottom - 10 }, text);
}
function later(f, ms, then) { clearTimeout(timer); timer = setTimeout(() => { name(f); then?.(); }, ms); }
const gone = () => { clearTimeout(timer); if (over) tip(); over = null; };
addEventListener("pointerover", (e) => {
  if (e.pointerType === "touch") return;
  const f = faceOf(e.target);
  if (f === over) return;
  gone();
  if (f) { over = f; later(f, 350); }
});
document.documentElement.addEventListener("pointerleave", gone);
addEventListener("focusin", (e) => { const f = faceOf(e.target); if (f && f.matches(":focus-visible")) { gone(); over = f; name(f); } });
addEventListener("focusout", gone);
addEventListener("pointerdown", (e) => {
  gone();
  held = false;
  const f = e.pointerType === "touch" && faceOf(e.target);
  if (f) { over = f; later(f, 450, () => { held = true; }); }
});
for (const t of ["pointerup", "pointercancel"]) addEventListener(t, (e) => { if (e.pointerType === "touch") { clearTimeout(timer); if (held) timer = setTimeout(gone, 1500); else over = null; } });
// Holding a button is a way to ask its name, not to press it.
addEventListener("click", (e) => { if (held && faceOf(e.target)) { held = false; e.preventDefault(); e.stopImmediatePropagation(); } }, true);
addEventListener("contextmenu", (e) => { if (e.pointerType === "touch" && faceOf(e.target)) e.preventDefault(); });
