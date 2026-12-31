// Finding the sections of a paper. Run with: node --test tests/outline.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { flatten, headings, current } from "../web/outline.js";

const at = (str, y, font = "body", h = 10, x = 50) => ({ str, width: str.length * h * 0.45, height: h, fontName: font, hasEOL: true, transform: [h, 0, 0, h, x, y] });
const text = (y) => at("running text of the paper that goes on over the full width of the column", y);
const short = (list) => list.map((h) => [h.level, h.title, h.page]);

test("an outline inside the paper's title, with marks that take no room", () => {
  const o = [{ title: "A paper", dest: "t", items: [{ title: "\ufeff1\ufeff Intro", dest: "a", items: [{ title: "1.1 Why", dest: "b", items: [] }] }, { title: "Web page", dest: null, items: [] }] }];
  assert.deepEqual(flatten(o), [{ title: "1 Intro", dest: "a", level: 0 }, { title: "1.1 Why", dest: "b", level: 1 }]);
  assert.deepEqual(flatten(null), []);
});
test("numbered headings, one over two lines, but not list items, axis labels or sentences", () => {
  const one = [at("Abstract", 760, "bold"), text(740), { ...at("1", 720, "bold", 12), hasEOL: false }, at("Introduction", 720, "bold", 12, 75), text(700), at("2 of the programs failed", 690), at("40", 680, "sans", 7),
    at("1.1", 660, "bold"), at("Why This Matters to People Who", 660, "bold", 10, 75), at("Read Papers", 648, "bold"), text(630), at("7 Things", 620, "bold")];
  const two = [at("2. Method", 760, "bold", 12), text(740), at("2.1. Data", 720, "bold"), text(700), at("References", 680, "bold", 12), text(660), at("A Proofs", 640, "bold", 12), at("A.1 Lemma", 620, "bold"), text(600), text(590)];
  const h = headings([one, two]);
  assert.deepEqual(short(h), [[0, "Abstract", 1], [0, "1 Introduction", 1], [1, "1.1 Why This Matters to People Who Read Papers", 1], [0, "2. Method", 2], [1, "2.1. Data", 2], [0, "References", 2], [0, "A Proofs", 2], [1, "A.1 Lemma", 2]]);
  assert.deepEqual([h[1].x, h[1].y], [50, 732]);
});
test("Roman numbers with letters under them, and authors in the references", () => {
  const p = [at("I. INTRODUCTION", 760), text(740), at("II. APPROACH", 720), at("A. Overview", 700, "italic"), text(690), at("B. Details", 680, "italic"), text(670), at("III. RESULTS", 660), at("A. Speed", 640, "italic"), text(630), at("REFERENCES", 620), at("B. Smith and C. Jones, A study of things", 600, "body", 8), text(590)];
  assert.deepEqual(short(headings([p])).map(([l, t]) => l + t), ["0I. INTRODUCTION", "0II. APPROACH", "1A. Overview", "1B. Details", "0III. RESULTS", "1A. Speed", "0REFERENCES"]);
});
test("headings without numbers look like the well-known ones", () => {
  const p = [at("Introduction", 760, "bold", 12), text(740), at("Cows read slowly", 720, "bold", 12), text(700), at("a bold phrase", 690, "bold"), at("Discussion", 680, "bold", 12), text(660)];
  assert.deepEqual(short(headings([p])).map((h) => h[1]), ["Introduction", "Cows read slowly", "Discussion"]);
});
test("a printed table of contents is passed over, and a paper without headings has none", () => {
  const toc = [at("Contents", 760, "bold"), at("1 Introduction 2", 740, "bold"), at("2 Method 3", 720, "bold")];
  assert.deepEqual(short(headings([toc, [at("1 Introduction", 760, "bold"), text(740)], [at("2 Method", 760, "bold"), text(740)]])), [[0, "1 Introduction", 2], [0, "2 Method", 3]]);
  assert.deepEqual(headings([[text(700), text(690)], []]), []);
});
test("the section being read, also when the next column starts higher up", () => {
  assert.equal(current([100, 500, 900], 50), -1);
  assert.equal(current([100, 500, 900], 500), 1);
  assert.equal(current([100, 500, 200, 900], 300), 0);
  assert.equal(current([100, 500, 200, 900], 600), 2);
  assert.equal(current([], 5), -1);
});
