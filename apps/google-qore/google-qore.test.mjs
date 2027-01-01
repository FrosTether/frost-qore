import test from "node:test"; import assert from "node:assert/strict"; import { readFileSync } from "node:fs";
const html = readFileSync(new URL("./index.html", import.meta.url), "utf8");
const math = html.slice(html.indexOf("// math:start"), html.indexOf("// math:end"));
const { probabilities, sample } = new Function(math + "; return { probabilities, sample };")();
const near = (got, want) => got.forEach((p, i) => assert.ok(Math.abs(p - want[i]) < 1e-12, `${got} vs ${want}`));
test("the four presets give the odds the page promises", () => {
  near(probabilities(90, true, ""), [.5, 0, 0, .5]);   // Bell pair: only 00 and 11
  near(probabilities(90, true, "X"), [0, .5, .5, 0]);  // Opposite: only 01 and 10
  near(probabilities(90, false, "H"), [.25, .25, .25, .25]); // Independent
  near(probabilities(0, false, ""), [1, 0, 0, 0]);     // Reset to 00
});
test("odds always add up to 1", () => { for (let a = 0; a <= 180; a += 7) for (const c of [true, false]) for (const x of ["", "X", "H"]) assert.ok(Math.abs(probabilities(a, c, x).reduce((s, p) => s + p) - 1) < 1e-12); });
test("the left bit is q0: turning q0 alone gives 10", () => near(probabilities(180, false, ""), [0, 0, 1, 0]));
test("sampling never picks an outcome with zero odds, and counts add up", () => {
  let seed = 1; const rand = () => (seed = seed * 16807 % 2147483647) / 2147483647;
  const c = sample(probabilities(90, true, ""), 8192, rand); assert.equal(c[1] + c[2], 0); assert.equal(c.reduce((s, n) => s + n), 8192); assert.ok(c[0] > 3800 && c[3] > 3800);
  assert.deepEqual(sample([0, 0, 0, 1], 5, () => 0.9999999), [0, 0, 0, 5]);
});
test("the page's script still parses", () => { const js = html.slice(html.lastIndexOf("<script>") + 8, html.lastIndexOf("</script>")); assert.doesNotThrow(() => new Function(js)); });
