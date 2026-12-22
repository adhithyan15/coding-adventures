# UI92 audit reports

These are the five working reports behind
[UI92](../../UI92-mosaic-verified-building-blocks.md), the VER audit of
Mosaic, written on 2026-12-21 against `origin/main` at `aade1bf9c6`.

| File | Scope |
|---|---|
| [CHECKLIST.md](CHECKLIST.md) | The checklist every audit applied |
| [A1-compiler-core.md](A1-compiler-core.md) | Front ends, IR compilers, manifest, resolver, artifact builder, `mosaic-compile` |
| [A2-emitters.md](A2-emitters.md) | The 8 `mosaic-emit-*` backends and `mosaic-ir-to-layout` |
| [A3-runtimes.md](A3-runtimes.md) | `mosaic-app-*`, the flux libraries, the product app crates |
| [A4-components.md](A4-components.md) | `code/packages/mosaic/*`, the apps, MosaicBook, the gates |
| [A5-polyglot-ci.md](A5-polyglot-ci.md) | The 78 non-Rust Mosaic packages, CI and gates, repo-rule compliance |

**How to read them.** They are evidence, kept as written, not reviewed prose.
UI92 §2 says which findings were re-checked independently, and each issue
filed from them states how its evidence was checked. Paths under
`/tmp/claude-0/...` name scratch harnesses and probes that were not kept; the
cases needed to reproduce a finding are restated in its issue. Line numbers
refer to the audited commit and will drift.
