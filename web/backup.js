// Bringing a backup back.
import { say } from "./app.js";
import { api, el, fill } from "./ui.js";

export function restoreButton(cls, pending) {
  const pick = el("input", { type: "file", accept: ".zip", hidden: true, onchange: () => { const f = pick.files[0]; pick.value = ""; if (f) restore(f); } });
  const note = el("span", { class: "small" });
  const b = el("button", { type: "button", class: cls, onclick: () => pick.click() }, "Restore a backup");
  if (pending) fill(note, "A backup is waiting. Close PaperCow and open it again to finish. ", el("button", { type: "button", class: "text", onclick: async () => { try { await api("/restore", null, "DELETE"); fill(note, "Cancelled. Your library stays as it is."); } catch (e) { note.textContent = e.message; } } }, "Cancel the restore"));
  return el("span", { class: "restore" }, b, pick, " ", note);
}

function restore(file) {
  const d = document.getElementById("dlg"), err = el("p", { role: "status" });
  const go = el("button", { class: "solid", onclick: async () => {
    go.disabled = true;
    err.className = "";
    err.textContent = "Checking the backup…";
    const f = new FormData();
    f.append("file", file);
    try {
      const r = await api("/restore", f);
      fill(d, el("h2", {}, "The backup is ready"), el("p", {}, `It was made on ${new Date(r.made * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" })} and has ${r.papers} ${r.papers === 1 ? "paper" : "papers"}. Close PaperCow and open it again to finish.`),
        el("p", { class: "small soft" }, `The library you have now will be kept in ${r.aside}. Anything you change before closing goes there too.`),
        el("div", { class: "end" }, el("button", { class: "btn", onclick: async () => { d.close(); try { await api("/restore", null, "DELETE"); say("The restore was cancelled"); } catch (e) { say(e.message, true); } } }, "Cancel the restore"), el("button", { class: "solid", onclick: () => d.close() }, "OK")));
    } catch (e) { err.className = "nof"; err.textContent = e.message; go.disabled = false; }
  } }, "Restore");
  if (d.open) d.close();
  fill(d, el("h2", {}, "Restore this backup?"), el("p", {}, `The library in ${file.name} will take the place of the one you have now. The two are not merged.`),
    el("p", { class: "small soft" }, "Your present library is not deleted: it is moved to a folder of its own. API keys and the places of .bib files are not in backups, so set those again in Settings on a new computer."), err,
    el("div", { class: "end" }, el("button", { class: "btn", onclick: () => d.close() }, "Cancel"), go));
  d.showModal();
}
