// Keeping up: papers, authors and topics the user follows, and preprints that have been published.
import { ic } from "./icons.js";
import { say, openPaper } from "./app.js";
import { api, el, fill, plural, openKey, work } from "./ui.js";

const KIND = { paper: "Papers citing", author: "New papers by", topic: "New papers about" };

/** A button that starts or stops following something. */
export function followButton(kind, target, label, watch, words = "Follow") {
  const b = el("button", { class: "btn" });
  const draw = () => { fill(b, ic("bell", watch ? "Following" : words)); b.dataset.tip = watch ? "Following. Press to stop." : words + ". New ones are listed on your library page."; b.setAttribute("aria-pressed", String(!!watch)); };
  b.onclick = async () => {
    b.disabled = true;
    try {
      if (watch) { await api("/following/" + watch, null, "DELETE"); watch = null; }
      else {
        const d = await api("/following", { kind, target, label });
        const w = d.watches.find((x) => x.kind === kind && (x.target === target || x.label === label));
        watch = w?.id;
        if (w?.problem) say(`You’re following it, but the first look failed: ${w.problem} PaperCow will try again.`, true);
      }
    } catch (e) { say(e.message, true); }
    b.disabled = false;
    draw();
  };
  draw();
  return b;
}

/** One line on the library page saying what is new. Looks again while a check is running. */
export function updatesBar() {
  const bar = el("div", { class: "updates", role: "status" });
  const look = async () => {
    let d;
    try { d = await api("/updates"); } catch { return; }
    const n = d.new, p = d.published.length;
    fill(bar, (n > 0 || p > 0) && el("p", { class: "news" }, n > 0 && el("a", { href: "#following" }, `${plural(n, "new paper")} from what you follow`), n > 0 && p > 0 && ". ",
      p > 0 && el("a", { href: "#following" }, `${plural(p, "preprint")} in your library ${p === 1 ? "has" : "have"} been published`), "."),
      d.checking && el("p", { class: "small soft" }, "Looking for new papers…"));
    if (d.checking) setTimeout(() => { if (bar.isConnected) look(); }, 3000);
  };
  look();
  return bar;
}

export async function followingView(box) {
  const top = [el("button", { class: "text", onclick: () => { location.hash = ""; } }, ic("back", "Back to your library")), el("h1", {}, "Following")];
  fill(box, top, el("p", { class: "soft", role: "status" }, "Loading…"));
  let d;
  try { d = await api("/following"); } catch (e) { return fill(box, top, el("p", { class: "warn" }, e.message)); }
  if (location.hash === "#following") draw(d);

  function draw(d) {
    const act = async (job) => { try { const n = await job(); if (location.hash === "#following") draw(n); } catch (e) { say(e.message, true); } };
    const topic = el("input", { placeholder: "A topic, such as sleep and memory", "aria-label": "Topic to follow" });
    const check = el("button", { class: "btn", disabled: d.checking, onclick: () => { check.disabled = true; check.textContent = "Checking…"; act(() => api("/following/check", {})); } }, d.checking ? "Checking…" : ic("refresh", "Check now"));
    const total = d.watches.reduce((n, w) => n + w.new_count, 0);
    const list = (l) => el("ul", { class: "works" }, l.map((w) => work(w, { open: () => openPaper(openKey(w)) })));
    fill(box, top,
      el("p", { class: "soft" }, "PaperCow looks for new papers when it starts and twice a day while it is open. To follow a paper, use its Cited by panel; to follow a person, open their profile under People."),
      el("form", { class: "row find", onsubmit: (e) => { e.preventDefault(); const v = topic.value.trim(); if (v) act(() => api("/following", { kind: "topic", target: v })); } }, topic, el("button", { class: "solid" }, ic("bell", "Follow topic"))),
      d.watches.length > 0 && el("div", { class: "row" }, check, total > 0 && el("button", { class: "btn", onclick: () => act(() => api("/following/seen", {})) }, ic("check", "Mark all as seen"))),
      d.published.length > 0 && el("section", { class: "sec" }, el("h2", {}, "Preprints that have been published"),
        el("ul", { class: "works" }, d.published.map((p) => el("li", {}, el("a", { class: "t", href: "#paper=" + p.id }, p.title), el("span", { class: "small soft" }, `Now in ${p.venue}${p.year ? `, ${p.year}` : ""}. Open it to switch to the published version.`))))),
      d.watches.map((w) => el("section", { class: "sec" }, el("h2", {}, `${KIND[w.kind]} ${w.kind === "paper" ? `“${w.label}”` : w.label}`),
        el("div", { class: "row small" }, el("span", { class: "soft" }, w.checked ? `Last checked ${new Date(w.checked * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" })}.` : "Not checked yet."),
          w.new_count > 0 && el("button", { class: "text", onclick: () => act(() => api("/following/seen", { id: w.id })) }, ic("check", "Mark as seen")),
          el("button", { class: "text", onclick: () => act(() => api("/following/" + w.id, null, "DELETE")) }, ic("close", "Stop following"))),
        w.problem && el("p", { class: "warn small" }, w.problem),
        w.new.length ? [el("h3", {}, `New (${w.new_count})`), list(w.new), w.new_count > w.new.length && el("p", { class: "small soft" }, `Only the latest ${w.new.length} are shown.`)] : w.checked && el("p", {}, "Nothing new."),
        w.earlier.length > 0 && el("details", {}, el("summary", {}, "Latest ones already seen"), list(w.earlier)))),
      !d.watches.length && el("p", {}, "You’re not following anything yet."));
  }
}
