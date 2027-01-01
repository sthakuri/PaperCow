// Highlights and drawings for a PDF. Run with: node --test tests/annotate.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { joined, highlightOf, inkOf, rgb } from "../web/annotate.js";

const flip = (x, y) => [x, 800 - y];
test("pieces of a line become one box, and lines don't overlap", () => {
  assert.deepEqual(joined([{ x: 10, y: 100, w: 30, h: 10 }, { x: 43, y: 100, w: 50, h: 10 }, { x: 10, y: 108, w: 40, h: 10 }]), [{ x: 10, y: 100, w: 83, h: 8 }, { x: 10, y: 108, w: 40, h: 10 }]);
  assert.equal(joined([{ x: 10, y: 100, w: 30, h: 10 }, { x: 300, y: 100, w: 30, h: 10 }]).length, 2, "the other column");
});
test("a highlight with a note", () => {
  const h = highlightOf({ page: 3, color: "blue", note: "Why?", at: 1700000000 }, [{ x: 10, y: 100, w: 30, h: 10 }], flip);
  assert.deepEqual([h.pageIndex, h.color, h.rect, h.quadPoints], [2, [165, 210, 255], [10, 690, 40, 700], [10, 700, 40, 700, 10, 690, 40, 690]]);
  assert.deepEqual(h.outlines, [[10, 700, 40, 700, 40, 690, 10, 690]]);
  assert.equal(h.popup.contents, "Why?");
  assert.equal(h.date, 1700000000000);
  assert.equal("popup" in highlightOf({ page: 1, color: "blue", note: "" }, [{ x: 0, y: 0, w: 1, h: 1 }], flip), false);
});
test("a drawn line", () => {
  const i = inkOf({ page: 1, width: 2, points: [0.1, 0.1, 0.5, 0.2, 0.1, 0.5] }, rgb("#c8281e"), { width: 500, height: 800 }, flip);
  assert.deepEqual([i.color, i.thickness, i.paths.points], [[200, 40, 30], 1, [[50, 720, 100, 720]]]);
  assert.deepEqual(i.paths.lines[0].slice(4, 6), [50, 720]);
  assert.deepEqual(i.rect, [49, 719, 101, 721]);
});
