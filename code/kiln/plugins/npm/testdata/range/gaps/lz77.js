// What V8 reports as executed although it did not run (KILN22 section 4.5,
// "What it still does not show").  Everything passed to eat(1) here is skipped;
// eat(0) runs, so that eat counts as called.  score() ends by making an array
// of length -skipped, which throws, and so fails generate.sh, if any skipped
// code did run; it needs no branch of its own.
let skipped = 0;
function eat(x) { skipped += x; return x; }
function boom() { throw new Error("boom"); }
// 1. Code after a call that throws, in the same block.
function afterThrow() { boom(); eat(1); eat(1); eat(1); }
// 2. A logical assignment whose right side is not needed.
function nullish(c) { c.v ??= [eat(1), eat(1)]; }
function or(c) { c.v ||= [eat(1), eat(1)]; }
function and(c) { c.v &&= eat(1) + eat(1); }
// 3. A default that is not needed, of a parameter or of a destructured name.
function parameter(a = eat(1) + eat(1)) { return a; }
function destructured(o) { const { a = eat(1) + eat(1) } = o; return a; }
// 4. The arguments after one that throws.
function argument() { return eat(boom() + eat(1)) + eat(1); }
// 5. The update of a loop that always leaves from its body.
function update() { for (let i = 0;; i += eat(1) + eat(1)) {
    return i;
} }
// 6. The condition of a do-while that the body always leaves.
function condition() { do {
    return 1;
} while (eat(1)); }
// 7. The update of a loop whose body never runs.
function never() { for (let i = 0; i < 0; i += eat(1)) { } }
// 8. As 1, with the throw and the skipped code both inside a try block.
function inside() { try {
    boom();
    eat(1);
    eat(1);
}
catch {
    eat(0);
} }
export function score(n) {
    eat(0);
    for (const f of [afterThrow, argument]) {
        try {
            f();
        }
        catch {
            eat(0);
        }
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
//# sourceMappingURL=lz77.js.map