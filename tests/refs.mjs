// Mentions of figures, tables and sections, and where those are. Run with: node --test tests/refs.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { mentions, sectionOf, figureOf, figureBox, sectionBox } from "../web/refs.js";
import { linesOf } from "../web/outline.js";

const short = (t) => mentions(t).map((m) => `${m.kind} ${m.num} [${t.slice(m.from, m.to)}]`);
test("mentions in running text", () => {
  assert.deepEqual(short("As Figure 3 and Fig. 4a show, Table II (see Section 4.1.) and §2.3, Algorithm 1, Listing 2"), ["figure 3 [Figure 3]", "figure 4 [Fig. 4a]", "table II [Table II]", "section 4.1 [Section 4.1]", "section 2.3 [§2.3]", "algorithm 1 [Algorithm 1]", "listing 2 [Listing 2]"]);
  assert.deepEqual(short("Figures 3, 4 and 5 and Sections II-A and III"), ["figure 3 [Figures 3]", "figure 4 [4]", "figure 5 [5]", "section II-A [Sections II-A]", "section III [III]"]);
  assert.deepEqual(short("in Appendix B.1 and\nFigure\n7 shows"), ["section B.1 [Appendix B.1]", "figure 7 [Figure\n7]"]);
});
test("no mention in a caption, in one number after a singular, or in other words", () => {
  assert.deepEqual(short("Figure 3: The cow reads\nTable 2. Counts\n"), []);
  assert.deepEqual(short("Figure 3 and 4 cows"), ["figure 3 [Figure 3]"]);
  assert.deepEqual(short("configure 3, tables 4kg, section headings, Table of contents"), []);
});
test("sections by their number, however the paper writes it", () => {
  const plain = [{ title: "1 Introduction", level: 0 }, { title: "2. Method", level: 0 }, { title: "2.1 Data", level: 1 }, { title: "A Proofs", level: 0 }, { title: "A.1 Lemma", level: 1 }];
  for (const [n, t] of [["2", "2. Method"], ["2.1", "2.1 Data"], ["A", "A Proofs"], ["A.1", "A.1 Lemma"]]) assert.equal(sectionOf(plain, n).title, t);
  assert.equal(sectionOf(plain, "7"), null);
  const ieee = [{ title: "I. INTRODUCTION", level: 0 }, { title: "II. APPROACH", level: 0 }, { title: "A. Overview", level: 1 }, { title: "III. RESULTS", level: 0 }, { title: "A. Speed", level: 1 }];
  assert.equal(sectionOf(ieee, "III-A").title, "A. Speed");
  assert.equal(sectionOf(ieee, "II.A").title, "A. Overview");
  assert.equal(sectionOf([{ title: "III-A Origin", level: 1 }], "III-A").title, "III-A Origin");
  const named = [{ title: "A Motivating Example", level: 0, dest: "section.2" }, { title: "Design", level: 0, dest: "section.3" }, { title: "Checker", level: 1, dest: "subsection.3.1" }, { title: "Prompts", level: 0, dest: "appendix.A" }];
  assert.equal(sectionOf(named, "3.1").title, "Checker");
  assert.equal(sectionOf(named, "A").title, "Prompts");
});
test("figures by kind and number", () => {
  const items = [{ label: "Supplementary Table 1" }, { label: "Fig. 1" }, { label: "Table 1" }, { label: "TABLE II" }, { label: "Algorithm 1" }, { label: "Figure 12" }];
  assert.equal(figureOf(items, "figure", "1").label, "Fig. 1");
  assert.equal(figureOf(items, "table", "1").label, "Table 1");
  assert.equal(figureOf(items, "table", "II").label, "TABLE II");
  assert.equal(figureOf(items, "algorithm", "1").label, "Algorithm 1");
  assert.equal(figureOf(items, "figure", "2"), null);
});

const at = (str, x, y, width, font = "body", h = 10) => ({ str, width, height: h, fontName: font, hasEOL: true, transform: [h, 0, 0, h, x, y] });
const body = (x, y, w = 240) => at("running text of the paper that fills the whole column", x, y, w);
const view = [0, 0, 612, 792];
test("a figure over its caption in the left column", () => {
  const items = [];
  for (let y = 740; y > 60; y -= 12) items.push(body(320, y));
  for (let y = 740; y > 600; y -= 12) items.push(body(50, y));
  items.push(at("Start", 100, 520, 30, "sans", 7), at("Figure 2: The cow and what it reads over the", 50, 400, 240, "cap", 9), at("day", 50, 389, 20, "cap", 9));
  for (let y = 360; y > 60; y -= 12) items.push(body(50, y));
  const [x0, y0, x1, y1] = figureBox(linesOf(items, 1), { kind: "figure", label: "Figure 2", quote: "Figure 2: The cow and what it reads over the" }, view);
  assert.ok(x0 < 50 && x1 > 290 && x1 < 320, `${x0} ${x1}`);
  assert.ok(y0 > 370 && y0 < 389 && y1 > 590 && y1 < 610, `${y0} ${y1}`);
});
test("a table under its caption over both columns", () => {
  const items = [at("Table 1: Counts of cows and papers in every field of research that we looked at", 120, 740, 380, "cap", 9), at("Field", 60, 720, 30, "sans", 8), at("Cows", 400, 720, 30, "sans", 8), at("Logic", 60, 708, 30, "sans", 8)];
  for (let y = 680; y > 60; y -= 12) items.push(body(50, y), body(320, y));
  const [x0, y0, x1, y1] = figureBox(linesOf(items, 1), { kind: "table", label: "Table 1", quote: "Table 1: Counts of cows and papers" }, view);
  assert.ok(x0 < 50 && x1 > 560 && y0 > 685 && y0 < 708 && y1 > 748 && y1 < 760, `${[x0, y0, x1, y1]}`);
});
test("rows of a table set like the text don't end it, and a figure made of text is still shown", () => {
  const row = (y) => ["Logic of cows", "twelve papers", "yes"].map((s, i) => ({ ...at(s, 50 + i * 90, y, 68), hasEOL: i === 2 })), items = [at("Table 4: Counts", 50, 740, 80, "cap", 9)];
  for (let y = 720; y > 600; y -= 12) items.push(...row(y));
  for (let y = 560; y > 60; y -= 12) items.push(body(50, y));
  assert.ok(figureBox(linesOf(items, 1), { kind: "table", label: "Table 4", quote: "Table 4: Counts" }, view)[1] < 605);
  const prompt = [at("Figure 5: The prompt", 50, 400, 100, "cap", 9)];
  for (let y = 740; y > 60; y -= 12) if (Math.abs(y - 400) > 14) prompt.push(body(50, y));
  assert.ok(figureBox(linesOf(prompt, 1), { kind: "figure", label: "Figure 5", quote: "Figure 5: The prompt" }, view)[3] > 600);
});
test("no caption on the page, and the start of a section in the right column", () => {
  const items = [];
  for (let y = 740; y > 60; y -= 12) items.push(body(50, y), body(320, y));
  const lines = linesOf(items, 1);
  assert.equal(figureBox(lines, { kind: "figure", label: "Figure 9", quote: "Figure 9: No" }, view), null);
  const b = sectionBox(lines, 320, 500, view);
  assert.ok(b[0] > 290 && b[2] > 560 && b[3] === 504 && b[1] < 320, String(b));
  assert.ok(sectionBox(lines, null, 500, view)[0] < 50);
});
