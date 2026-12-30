# Mosaic component contract pilots (UI95)

Three pilot Warrant contracts for Mosaic components, written to the convention in
[UI95](../../UI95-mosaic-component-warrants.md):

| Component | Package | Contract |
|---|---|---|
| Button | `mosaic-pkg-toolkit` | [`mosaic-pilot-button`](../mosaic-pilot-button/mosaic-pilot-button.warrant) |
| SegmentedControl | `mosaic-pkg-toolkit` | [`mosaic-pilot-segmented-control`](../mosaic-pilot-segmented-control/mosaic-pilot-segmented-control.warrant) |
| Accordion | `mosaic-pkg-toolkit` | [`mosaic-pilot-accordion`](../mosaic-pilot-accordion/mosaic-pilot-accordion.warrant) |

They are here, not in their packages, only until the real gate (UI95 brick W1)
exists. Here the repository's Warrant sweep (`warrant-grammar`
`tests/v0_compat.rs`) parses and checks them on every CI run. Brick C1 moves
them to `src/<Export>.warrant` in their package.

## What is checked, and by what

| Check | By | Status |
|---|---|---|
| Parse and type-check (Warrant v1) | `warrant-grammar` sweep, in CI | checked |
| Every model example ground-evaluates true | a scratch driver (UI95 Appendix A.2) | run, not in CI |
| Names match the component's `.mil`/`.mll`/`.msl` both ways, text twins, stories, prelude identity, checklist | `mosaic-warrant-gate` (brick W1), in its own `BUILD` | checked |
| Claims and subject examples against a backend | needs a node adapter (UI95 §5.3) | **not run** |

## Regenerating

The `.warrant` files are generated. Edit `prototype/templates/<Name>.warrant.in`,
where text is written as `<<text>>`, and run:

```bash
python3 code/specs/contracts/mosaic-component-pilots/prototype/build_pilots.py
```

It writes each `<<text>>` as a `b"hex"` literal followed by its `t"…"` twin
comment (VER04l text literals are specified but not implemented). Then run the
gate from the repository root (it replaces `prototype/check_pilots.py`, which is
kept as the record of the original 23 negative controls):

```bash
cargo run --manifest-path code/packages/rust/Cargo.toml -p mosaic-warrant-gate -- --pilots .
```

Lines that start `--| [VER04aa]` are proposed syntax from
[VER04aa](../../VER04aa-warrant-external-names.md). No Warrant checker reads
them yet; the v1 line under each is its stand-in.
