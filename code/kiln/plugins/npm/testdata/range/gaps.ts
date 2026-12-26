// What V8 reports as executed although it did not run (KILN22 section 4.5,
// "What it still does not show").  Everything passed to eat(1) here is skipped;
// eat(0) runs, so that eat counts as called.  score() ends by making an array
// of length -skipped, which throws, and so fails generate.sh, if any skipped
// code did run; it needs no branch of its own.
let skipped = 0;
function eat(x: number): number { skipped += x; return x; }
function boom(): never { throw new Error("boom"); }

// 1. Code after a call that throws, in the same block.
function afterThrow(): void { boom(); eat(1); eat(1); eat(1); }

// 2. A logical assignment whose right side is not needed.
function nullish(c: { v?: number[] }): void { c.v ??= [eat(1), eat(1)]; }
function or(c: { v?: number[] }): void { c.v ||= [eat(1), eat(1)]; }
function and(c: { v: number }): void { c.v &&= eat(1) + eat(1); }

// 3. A default that is not needed, of a parameter or of a destructured name.
function parameter(a: number = eat(1) + eat(1)): number { return a; }
function destructured(o: { a?: number }): number { const { a = eat(1) + eat(1) } = o; return a; }

// 4. The arguments after one that throws.
function argument(): number { return eat(boom() + eat(1)) + eat(1); }

// 5. The update of a loop that always leaves from its body.
function update(): number { for (let i = 0; ; i += eat(1) + eat(1)) { return i; } }

// 6. The condition of a do-while that the body always leaves.
function condition(): number { do { return 1; } while (eat(1)); }

// 7. The update of a loop whose body never runs.
function never(): void { for (let i = 0; i < 0; i += eat(1)) {} }

// 8. As 1, with the throw and the skipped code both inside a try block.
function inside(): void { try { boom(); eat(1); eat(1); } catch { eat(0); } }

export function score(n: number): number {
  eat(0);
  for (const f of [afterThrow, argument]) {
    try { f(); } catch { eat(0); }
  }
  nullish({ v: [] });
  or({ v: [] });
  and({ v: 0 });
  parameter(n);
  destructured({ a: n });
  update();
  condition();
  never();
  inside();
  new Array(-skipped);
  return n;
}
