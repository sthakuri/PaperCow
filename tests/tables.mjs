// Reading tables from the places of words on a page. Run with: node --test tests/tables.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { readTable, csv } from "../web/tables.js";

const at = (str, x, y, width = str.length * 4) => ({ str, width, height: 8, transform: [8, 0, 0, 8, x, y] });
const text = (y, x = 50, n = 100) => at("Running text of the paper that goes on over the full width of the column ".repeat(2).slice(0, n), x, y, n * 4.6);

test("a table under its caption, with an empty cell and a heading over two columns", () => {
  const items = [text(700), at("Table 1. Speedups by program", 50, 660), at("Time (s)", 210, 640, 40), at("Program", 50, 628), at("before", 200, 628), at("after", 250, 628),
    at("fannkuch", 50, 616), at("1.0", 205, 616), at("-2.5", 252, 616), at("n-body", 50, 604), at("3.25", 252, 604), text(570), text(560)];
  assert.deepEqual(readTable(items, "Table 1", "Table 1. Speedups by program").rows, [["", "Time (s)", ""], ["Program", "before", "after"], ["fannkuch", "1.0", "-2.5"], ["n-body", "", "3.25"]]);
});
test("a table above its caption, in one of two columns", () => {
  const items = [];
  for (let y = 740; y > 80; y -= 12) items.push(text(y, 320, 50));
  for (let y = 500; y > 80; y -= 12) items.push(text(y, 50, 50));
  items.push(at("A", 60, 600), at("10", 150, 600), at("B", 60, 588), at("20", 150, 588), at("Table 2: Counts", 60, 560));
  const t = readTable(items, "Table 2", "Table 2: Counts");
  assert.deepEqual(t.rows, [["A", "10"], ["B", "20"]]);
  assert.equal(t.split, true);
});
test("a table above its caption, with the next table under it and a taller line beside it", () => {
  const items = [];
  for (let y = 744; y > 80; y -= 12) items.push({ ...text(y, 320, 50), transform: [9, 0, 0, 9, 320, y + 3] });
  items.push(at("A", 60, 612), at("10", 150, 612), at("B", 60, 600), at("20", 150, 600), at("Table 3: First", 60, 584),
    at("C", 60, 560), at("30", 150, 560), at("D", 60, 548), at("40", 150, 548), at("Table 4: Second", 60, 532));
  for (let y = 500; y > 80; y -= 12) items.push(text(y, 50, 50));
  assert.deepEqual(readTable(items, "Table 3", "Table 3: First").rows, [["A", "10"], ["B", "20"]]);
  assert.deepEqual(readTable(items, "Table 4", "Table 4: Second").rows, [["C", "30"], ["D", "40"]]);
});
test("powers stay powers", () => {
  const up = (str, x, y) => ({ str, width: 6, height: 5, transform: [5, 0, 0, 5, x, y + 3] });
  const items = [text(700), text(712), text(724), at("Table 5: Cost", 50, 660), at("A", 50, 640), at("2.3 · 10", 200, 640, 30), up("20", 230, 640), at("B", 50, 628), at("1.5 · 10", 200, 628, 30), up("−3", 230, 628)];
  assert.deepEqual(readTable(items, "Table 5", "Table 5: Cost").rows, [["A", "2.3 · 10^20"], ["B", "1.5 · 10^−3"]]);
});
test("no table, no guess", () => {
  assert.equal(readTable([text(700), at("Table 3: A picture", 50, 660), text(640), text(628)], "Table 3", "Table 3: A picture"), null);
  assert.equal(readTable([text(700)], "Table 4", "Table 4: Gone"), null);
});
test("CSV quotes what it must and holds no formulas", () => {
  assert.equal(csv([["a,b", 'say "x"', "-1.5", "=SUM(A1)", "-x"]]), '"a,b","say ""x""",-1.5,\'=SUM(A1),\'-x\r\n');
});
