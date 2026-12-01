# One Warrant definition, six native functions

The [three-input majority rule](majority.warrant) says that a result is true
when at least two inputs are true. It is small enough to inspect completely.
The normal Warrant frontend checks the definition. The example backend walks
that AST and emits a native Boolean function with no runtime dependency.

| Lane | Generated source | Native interface |
|---|---|---|
| Rust | [majority.rs](generated/majority.rs) | `pub fn majority_of_three(…) -> bool` |
| Go | [majority.go](generated/majority.go) | `func MajorityOfThree(…) bool` |
| Python | [majority.py](generated/majority.py) | `def majority_of_three(…) -> bool` |
| TypeScript | [majority.ts](generated/majority.ts) | `export function majorityOfThree(…): boolean` |
| C | [majority.c](generated/majority.c) | `bool majority_of_three(…)` |
| C++ | [majority.cpp](generated/majority.cpp) | `bool majority_of_three(…)` |

From the repository root, with the repository's Rust, Go, Python, and Node/npm
toolchains plus C11 and C++17 compilers on PATH:

```sh
python3 code/packages/rust/warrant-grammar/examples/source-showcase/verify.py
```

The harness generates each file again, checks it against the stored bytes,
then compiles or loads it and runs all eight inputs. TypeScript uses npm
to resolve the pinned TypeScript compiler. The independent oracle counts true
inputs. Every lane prints `8/8 Boolean combinations (00010111)` in lexicographic
input order, starting with three false inputs. Missing tools or any failed
lane stop verification.

To emit only one lane:

```sh
cargo run --quiet --locked --manifest-path code/packages/rust/Cargo.toml \
  -p coding_adventures_warrant_grammar --example emit_bool_model -- \
  code/packages/rust/warrant-grammar/examples/source-showcase/majority.warrant go
```

The source SHA-256 appears in every emitted file. When intentionally editing
the fixture, emit each lane to stdout and update the corresponding snapshots
with those bytes. The verifier only reads the repository and writes its
compilation inputs to a temporary directory. See the [subset contract](CONTRACT.md) for accepted expressions and
explicit refusals. These results are exhaustive tests of one Boolean fixture.
General language coverage and reverse proof links remain separate work.
