// The color of the paper: white, sepia or dark. Only how the pages look here; the PDF and prints stay as they are.
import { hidePop, popAt } from "./app.js";
import { el } from "./ui.js";

const KINDS = { white: "White", sepia: "Sepia", dark: "Dark" }, $ = (id) => document.getElementById(id);
const now = () => { try { return localStorage.paper in KINDS ? localStorage.paper : "white"; } catch { return document.body.dataset.paper || "white"; } };
const show = (k = now()) => { document.body.dataset.paper = k; };

export function wirePaper() {
  const b = $("paperColor"), shown = () => !$("pop").hidden && $("pop").classList.contains("papers");
  show();
  addEventListener("storage", (e) => { if (e.key === "paper") show(); }); // the paper beside this one
  let was = false;
  b.onpointerdown = () => { was = shown(); };
  b.onclick = () => {
    const open = was || shown();
    was = false;
    if (open) return hidePop();
    const r = b.getBoundingClientRect(), at = document.body.dataset.paper;
    popAt(r.left, r.bottom - 8, "Color of the pages", "slim papers", Object.entries(KINDS).map(([k, name]) => el("button", { class: "btn", "aria-pressed": String(k === at), onclick: () => {
      try { localStorage.paper = k; } catch { /* private mode */ }
      show(k);
      hidePop();
      b.focus({ preventScroll: true });
    } }, el("i", { class: "sheet " + k }), name)));
    $("pop").querySelector("[aria-pressed=true]")?.focus({ preventScroll: true });
  };
}
