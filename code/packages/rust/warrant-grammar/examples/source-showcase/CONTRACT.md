# Warrant Boolean source showcase

This example exercises a bounded slice of the forward source-generation design
in [VER33 §7](../../../../../specs/VER33-warrant-algorithm-definition-language.md).

The input is one type-checked Warrant v1 algorithm-profile model. It accepts
one to eight Bool parameters and returns Bool. Its body can use parameter
references, Boolean literals, parentheses, `not`, `and`, and `or`. Names use
lowercase, alphabetic snake case with at least two words and avoid reserved
target spellings. Every parameter must appear in the body. Other declarations
and constructs are refused before any source is emitted. The example caps
parser nesting at 32 and the AST node budget at 256 before recursive checking.

The CLI writes one deterministic, runtime-free function to stdout for a
requested lane. It preserves Warrant names in a provenance header with the
source digest. Function and parameter spelling follows each target's convention.

The demonstration generates Rust, Go, Python, TypeScript, C, and C++ from one
three-input majority model. The verification command compares the emitted
files to checked-in snapshots and runs all eight Boolean input combinations
in each lane against a separately expressed count-based oracle. The result
describes tested behavior of this fixture. It carries no reverse code-link
certificate or whole-lane equivalence claim.
