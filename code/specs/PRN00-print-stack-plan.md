# PRN00 — Composable print stack: plan

| Field | Value |
|---|---|
| Status | Draft (plan; implementation not started) |
| Builds on | TXT00, P2D00, D12, VER00, VER01, VER05, VER06 |
| Tracking | https://github.com/adhithyan15/coding-adventures/issues/22650 (Rust VER tooling gaps) |

## Context

Goal: generic, reusable Rust building blocks where every layer between "some
content" and "a physical device" has its own interface, at least one real
implementation, and a fake that injects that layer's failures. First milestone:
print "Hello World" on a Brother QL-800 (USB, 300 dpi, 62 mm continuous tape)
using only code from this repo — text, layout, rendering, printer command
language, transport, USB.

Constraints:
- Generic building blocks. Not tied to one printer, product or company. No
  third-party business details go into specs, code, commits or PRs.
- Every layer gets failure simulation and tests that show how it handles them.
- Existing crates on the path predate the VER program: add property, fuzz-style
  and malformed-input tests so they return errors instead of panicking.
- Text: built-in bitmap font first; outline fonts later behind the same interface.
- USB: our own cross-OS USB host abstraction. **macOS backend first** (first development host is macOS), Linux (usbdevfs) second for the Pi, Windows specified only.
  Later targets include bare metal (Arduino-class), so cores stay `no_std + alloc`.
- No shared code calls the OS. Every OS service (USB, files, clock, sockets) is
  an interface with one implementation per OS, chosen only in the program's `main`.
- Work is done by **Sonnet and Haiku subagents**. The main session is backlog
  coordinator: plans, briefs, reviews, integrates.
- **Pause after planning.** Implementation resumes on a macOS host (see the
  last section), because the macOS backend and the QL-800 can only be built and
  tested on a macOS host.

## Architecture (one interface per layer; real impls + fakes beside it)

```
content     "Hello World" + JobOptions
  │ layout-ir / layout-block (reuse) + layout-text-measure-trio (new)
layout      PositionedNode in points
  │ layout-to-paint (reuse), device_pixel_ratio = dpi / 72
paint IR    PaintScene with PaintGlyphRun { font_ref: "bitmap-font:..." } (reuse)
  │ paint-vm-mono (new) using bitmap-font + text-bitmap-font (new)
raster      MonoBitmap (new): packed 1-bit rows + dpi
  │ printer-dialect trait (new) → brother-ql-raster (new); zpl/tspl later
bytes       Vec<u8> job stream + status request / status parse
  │ byte-transport trait (new) → usb-printer-class pipe | memory fake | tcp later
usb class   usb-printer-class (new): GET_DEVICE_ID/1284, GET_PORT_STATUS, SOFT_RESET
  │ usb-host-core traits (new, no_std)
usb host    usb-host-macos (IOKit, FIRST) | usb-host-linux (usbdevfs) | usb-host-fake
device      QL-800 (real) | simulated QL-800 (fake: decodes raster back to MonoBitmap)

printer (new): Printer<D: PrinterDialect, T: ByteTransport, C: Clock>
  print(&MonoBitmap, &JobOptions) -> PrintOutcome { Printed, Failed(PrinterStatus), InDoubt }
fault-plan (new, no_std): shared fault mechanism for every fake
program print-hello (new): the only place concrete implementations are chosen
```

### Reused as-is (paths under `code/packages/rust/`)
- `layout-ir` (`LayoutNode`, `Constraints`, `TextMeasurer`), `layout-block`
  (`layout_block`), `layout-to-paint` (`layout_to_paint(&PositionedNode,
  &LayoutToPaintOptions{ width, height, device_pixel_ratio, shaper, metrics,
  resolver, .. }) -> PaintScene`, one `PaintGlyphRun` per line).
- `text-interfaces` (TXT00 `FontResolver` / `FontMetrics` / `TextShaper`, shared `Handle`).
- `paint-instructions` (`PaintScene`, `PaintGlyphRun`, `PaintRect`).
- `paint-vm-runtime` (`trait PaintRenderer`, `PaintBackendRegistry`; needs one new
  `PaintBackendFamily` variant, e.g. `Mono`).
- `pixel-container`, `png` + `paint-codec-png` (preview PNGs), `rng` (seeded
  faults), `wall-clock` (`Clock`, `FixedClock`, `AdvancingClock`).
- `test-bootstrap` (TF01 harness with the Rust property/fuzz lanes — verify its
  API first).
- Patterns to copy, not import: `vault-pm-storage` `FaultInjectingObjectStore`
  (FIFO of one-shot `(operation, effect)` faults incl. "committed then network
  lost"); `board-vm-usb-cdc` (byte-stream trait + fake); `objc-bridge` /
  `text-native-coretext` for Apple FFI style; `board-vm-serial` capability
  manifest for device nodes; `vault-webauthn-ctap2-hid` manifest for `ffi call`.

### New crates (one spec section each)
| # | Crate | Purpose | Key failure cases its fake/tests cover |
|---|---|---|---|
| 1 | `bitmap-font` (no_std) | Bitmap font format + one built-in ASCII font (self-authored or public-domain glyphs; licence in README) | missing glyph → `.notdef` + report; zero/huge scale; malformed font data |
| 2 | `text-bitmap-font` | TXT00 trio over `bitmap-font`, `font_ref = "bitmap-font:<name>@<scale>"`, LTR | unknown font_ref; unsupported codepoints; empty text |
| 3 | `layout-text-measure-trio` | Generic `TextMeasurer` over any TXT00 trio (today's only real one is OS-bound) | text wider/taller than page → explicit overflow result |
| 4 | `mono-bitmap` (no_std) | Packed 1-bit bitmap: set/get/fill_rect/blit/rows, threshold to/from `PixelContainer` | dimension overflow, allocation limit, out-of-bounds blits clip |
| 5 | `paint-vm-mono` | `impl PaintRenderer` + `render_mono(&PaintScene) -> MonoBitmap`: Rect, axis Line, Group(translate), Clip, GlyphRun(bitmap-font) | unsupported instruction → typed error; NaN/inf/negative geometry; scene larger than limit |
| 6 | `fault-plan` (no_std) | `FaultPlan<Op, Effect>`: one-shot FIFO + seeded random faults (`rng`), with a trace | — (tested by property tests on its own ordering/determinism) |
| 7 | `byte-transport` | `trait ByteTransport { write_all(&[u8], deadline); read(&mut [u8], deadline); close() }` + `MemoryTransport` fake | timeout, partial write, disconnect mid-write, busy, slow |
| 8 | `usb-host-core` (no_std) | Descriptor parsers (device/config/interface/endpoint/string), `SetupPacket`, traits `UsbHost`, `UsbDevice` (claim, control, bulk_in/out with timeouts, reset), typed errors | malformed/truncated/looping descriptors (fuzzed) → errors, never panics |
| 9 | `usb-host-fake` | Simulated bus + scripted devices + simulated QL-800 that decodes received raster back into a `MonoBitmap` | stall, timeout, disconnect mid-transfer, short packet, babble/overflow, re-enumeration under new id, interface busy, access denied |
| 10 | `usb-host-macos` (cfg macOS) | IOKit `IOUSBLib` via own `extern "C"` + CoreFoundation glue; enumerate, open, claim, control/bulk with timeouts | mapped IOKit errors (`kIOReturn*`) → core error enum |
| 11 | `usb-host-linux` (cfg Linux) | usbdevfs via `libc` ioctls (`USBDEVFS_CLAIMINTERFACE`, `BULK`, `CONTROL`, driver detach) | errno → core error enum |
| 12 | `usb-printer-class` | Printer class over any `UsbDevice`: GET_DEVICE_ID + IEEE 1284 parser (`MFG`/`MDL`/`CMD`), GET_PORT_STATUS, SOFT_RESET; bulk pair as `ByteTransport` | malformed 1284 strings; no bulk IN (unidirectional) |
| 13 | `printer-dialect` | `trait PrinterDialect { encode(&MonoBitmap, &JobOptions); status_request(); parse_status(&[u8]) -> PrinterStatus }`, common `PrinterStatus`, `MediaSpec` (dots + mm, continuous/die-cut) | bitmap wider than head; wrong media |
| 14 | `brother-ql-raster` | QL raster encoder (invalidate, init, status request, media/quality, raster lines, print/cut), 32-byte status parser, QL-800 model table | truncated/garbage status bytes; every error-bit combination |
| 15 | `printer` | Composes dialect + transport + clock; status before/after each job; lost connection after bytes sent → `InDoubt`, never a silent retry | cover open mid-job, media out, ambiguous completion |
| 16 | program `code/programs/rust/print-hello` | `--text`, `--backend macos|linux|fake`, `--dry-run out.bin --preview out.png`; file output via an injected writer | — |

Cross-layer simulation test (in `printer` or a small `print-stack-sim` test
crate): seeded runs of the whole stack over `usb-host-fake` with generated fault
plans. Invariants checked every run: no panic; every job ends `Printed`,
`Failed` or `InDoubt`; never two physical prints of one job unless the first
was reported `InDoubt`; on `Printed`, the simulated printer's decoded bitmap
equals the rendered `MonoBitmap`.

### VER evidence bar (every new crate AND every reused crate we harden)
Decision: build the crates now with everything today's tooling allows, and
report each rung it cannot yet prove with the VER labels as an explicit,
unapproved exemption. Tooling work to close the gaps is a later effort.

Per crate, each implementing agent delivers:
1. **E1 unit + coverage.** Line gate in BUILD (Linux, tarpaulin ≥95%, no
   silent `--version` skip for new crates):
   `cargo tarpaulin --locked -p <c> --lib --tests --engine llvm --skip-clean --include-files '<c>/src/*' --fail-under 95 --out Stdout`.
   **Branch coverage** measured with the repo's documented method
   (`RUSTC_BOOTSTRAP=1`, `RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch"`,
   `llvm-profdata` + `llvm-cov report --show-branch-summary`, see
   `code/packages/rust/hnl-builder/README.md`), target ≥95%, figure recorded in
   the README and labelled **ungated** (no enforced gate exists yet).
2. **E3 properties.** Numbered invariants in the README, each a
   `check_property` test from `coding_adventures_test_bootstrap` (`src/pbt.rs`;
   example `graph/tests/shortest_path_property.rs`), fixed seed, `num_tests > 0`,
   correlated generators, and one deliberately broken mutant that must fail.
   Stateful layers (transport, USB fake, printer) get a hand-written
   operation-sequence generator + reference model (no Rust stateful API yet).
   Never print seeds/inputs on failure (VER00 §7.3).
3. **E4 fuzz.** `fuzz_target` (`test-bootstrap/src/fuzz.rs`; example
   `graph/tests/shortest_path_fuzz.rs`) over every untrusted input: font data,
   scenes, bitmaps, USB descriptors, 1284 strings, printer status bytes, raster
   streams. Wrap calls in `catch_unwind` → `Crash`, enforce step and allocation
   budgets (`src/counting_alloc.rs`) → `Timeout`/`Oom`, semantic edges only,
   opaque failure output. Labelled **semantic / black-box-uninstrumented**.
4. **Hostile-input tests** (`tests/hostile.rs`): NaN/inf/negative/huge numbers,
   truncated and oversized buffers, every error-bit combination, allocation limits.
5. **E5 SAT where possible.** Design for provability: pure crates are
   `#![forbid(unsafe_code)]`; parsers and bit-packing are small, fixed-width,
   loop-free helpers (e.g. one status byte → flags, one byte pack/unpack).
   Try Warrant + `warrant-ir` first (pattern: `specs/ct-compare.warrant`,
   `ct-compare/evidence.bindings`, `warrant-ir/tests/warrant_proofs.rs`); if the
   front end refuses, a DRAT-checked miter with `cdcl-sat` + `drat-check`
   (pattern: `fixed-point/tests/sat_q16_add_sub.rs`) labelled
   **proved-over-model**; otherwise **not-yet-provable** with the reason.
   Exhaustive tests stand in for small finite domains (all 256 byte values,
   all widths ≤ 64).
6. **E0 capabilities.** `required_capabilities.json`, `src/capabilities.rs`,
   `effect_certificate.json`, checked in BUILD with
   `ca-capability-analyzer --check-module` and `--verify-cert`.
7. **Unsafe / FFI crates** (`usb-host-macos`, `usb-host-linux` only): unsafe
   confined to a thin FFI seam behind a safe trait; the buffer/pointer logic
   runs under **Miri** against a fake seam (`cfg(not(miri))` on real calls);
   add the crate to the `miri-blocking` job in
   `.github/workflows/lang-runtime-safety.yml`. macOS coverage is
   **unmeasured** (no macOS coverage tooling) and reported so.
8. **Assurance report (VER01)** via `ca-assurance-report` with
   `--allow-unverified`: rungs that are not live are `not-live`, never `pass`;
   shortfalls are computed exemptions with `approved:false`.

Gap labels the PR description must list: branch coverage ungated; macOS FFI
coverage unmeasured; fuzzing semantic/black-box; SAT proofs partial
(`proved-over-model` / `not-yet-provable`); E2 simulated host `not-live` (our
fakes are tests, not the VER simulated host); publishing verdict `report-only`.

### Hardening of reused crates
Bring `pixel-container`, `paint-instructions`, `paint-vm-runtime`, `layout-ir`,
`layout-block`, `layout-to-paint`, `text-interfaces`, `png`, `paint-codec-png`,
`wall-clock`, `rng` up to the same bar (items 1–6). Fix every panic found, with
a regression test committed with the fix (VER00 §7.3: private triage for
anything already published). Key properties: no panic on NaN/inf/negative/huge
inputs; bounded allocation; PNG encode→decode round-trip; layout output stays
inside constraints.

## Repo conventions every agent must follow
- Specs first, committed before code. Prefixes checked unused on main: `PRN`
  (print stack), `USB` (USB host), `DIO` (device byte transports / fault plans).
  Plan: `PRN00` architecture, `PRN01` mono raster + paint-vm-mono, `PRN02`
  printer dialects + Brother QL, `PRN03` printer composition; `USB00` host core,
  `USB01` macOS, `USB02` Linux, `USB03` fake + printer class; `DIO00`
  byte-transport + fault-plan; bitmap font under the next free `FNT`/`TXT`
  numbers. Re-check with `ls code/specs | grep` on fresh main before naming.
- Each crate: `Cargo.toml` (name = dir name, edition 2021, path deps), `BUILD`
  (`cargo test --locked -p <name> -- --nocapture`; `BUILD_mac`/`BUILD_linux`
  for OS-only backends, fake-backed tests run on every OS), `README.md`,
  `CHANGELOG.d/_meta.md` + one shard `00010-<SLUG>-<sha256(heading)[:8]>.md`
  (no `CHANGELOG.md`), `required_capabilities.json` (schema v1; pure crates
  `[]`; Linux backend `fs read/write` on `/dev/bus/usb/*`; macOS backend
  `ffi call`; `unsafe` declared under `banned_construct_exceptions`).
- Add every crate to the explicit `members` list in `code/packages/rust/Cargo.toml`
  (validator fails otherwise). Use `scaffold-generator --language rust`, then
  replace its `CHANGELOG.md` with `CHANGELOG.d/`, add the manifest and `--locked`.
- Third-party crates: only names already on
  `code/specs/data/third-party-dependencies/rust-allowlist.json` (`libc`,
  `windows-sys`, … ). **No `rusb`/`nusb`/`pyo3`/`proptest`**; the allowlist cannot grow in a PR.
- Gates: `cargo clippy --all-targets -- -D warnings` (toolchain 1.100.0 from
  `mise.toml`), coverage ≥95% via tarpaulin in BUILD on Linux for libraries,
  no bare `#[ignore]`, no monkey patching (rule 20), literate comments (rule 14),
  DI everywhere (rule 16), host services injected (rule 17).
- Record any CI failure or surprise with `python3 code/scripts/lessons.py new`.

## Agent assignments and phases (coordinator = main session)

Each agent works in its own git worktree (`isolation: worktree`) on disjoint
crate directories; a Haiku integrator merges workspace `members` edits and runs
the build tool at the end of each phase. The coordinator reviews every diff
before it is merged into `claude/bold-cerf-qt04r9`.

| Phase | Agent | Work |
|---|---|---|
| 0 | Sonnet A | Write specs `PRN00–03`, `USB00–03`, `DIO00`, bitmap-font spec; update `code/specs/README.md` |
| 0 | Haiku 1 | Verify prefixes free, compute changelog shard names, prepare scaffolds for all crates (no logic) |
| 1 | Sonnet B | `bitmap-font`, `text-bitmap-font`, `layout-text-measure-trio` |
| 1 | Sonnet C | `mono-bitmap`, `paint-vm-mono` (+ `PaintBackendFamily` variant) |
| 1 | Sonnet D | `fault-plan`, `byte-transport` |
| 1 | Sonnet E | `usb-host-core`, `usb-host-fake` (simulated QL-800 depends on F's decoder → stub until phase 2) |
| 1 | Sonnet F | `printer-dialect`, `brother-ql-raster` (encoder + decoder used by the simulated printer) |
| 2 | Sonnet G | `usb-printer-class`, `printer`, cross-layer simulation test |
| 2 | Sonnet H | `usb-host-macos` (built and tested on a macOS host) |
| 2 | Sonnet I | `usb-host-linux` (built in the cloud container; hardware test on the Pi later) |
| 2 | Sonnet J1–J3 | Hardening of reused crates to the VER bar (split: layout/text, paint/pixel, png/rng/clock) |
| 2 | Sonnet P | SAT/Warrant pass across all new crates: attempt proofs, write miters, record labels, assurance reports |
| 2 | Haiku 3 | Branch-coverage measurement runs for every crate; record figures in READMEs |
| 3 | Sonnet K | `print-hello` program; golden files (raster `.bin`, preview `.png`) |
| each | Haiku 2 | Integrator: members list, BUILD/clippy/tarpaulin runs via build-tool, changelog/manifest checks, report failures back |
| end | Sonnet L | `/security-review` pass before push (required by CLAUDE.md), then PR + `/babysit-pr` |

## Verification
- Per crate: every BUILD line passes (tests, `--release` tests, clippy
  `-D warnings`, `cargo doc` with `-D warnings`, capability `--check-module` and
  `--verify-cert`, tarpaulin ≥95% line on Linux); branch figure ≥95% recorded;
  property mutants fail as expected; fuzz reports clean; Miri clean for the two
  FFI crates; assurance report checks with `--allow-unverified`.
- Repo: `cd code/programs/go/build-tool && go build -o build-tool . && ./build-tool`
  (diff-based vs `origin/main`), plus `third_party_dependency_policy.py check`,
  `cargo_lockfiles.py check`, `test_capability_taxonomy.py`, `lessons.py validate`.
- End to end without hardware: `print-hello --backend fake --text "Hello World"
  --dry-run out.bin --preview out.png`; golden comparison; simulated QL-800 decodes
  `out.bin` back to the same bitmap.
- On a macOS host with the QL-800 (Editor Lite off, DK-2205 62 mm loaded):
  `print-hello --backend macos --text "Hello World"` prints the label; then
  open the cover / remove the roll and confirm `status` reports it.
- Later on the Pi: same with `--backend linux`.

## Resuming on a macOS host

Gaps in Rust VER tooling are tracked in issue 22650.

Resume on a macOS host:
1. Tools: `xcode-select --install`; Homebrew; `brew install mise git go`;
   in the repo `mise install` (Rust 1.100.0 and other pins from `mise.toml`);
   `cargo install cargo-tarpaulin` is optional (Linux-only gate).
2. Claude Code: `curl -fsSL https://claude.ai/install.sh | bash`, then
   `claude auth login` with the same claude.ai account.
3. Repo: `git clone https://github.com/adhithyan15/coding-adventures.git`,
   `cd coding-adventures`, `git fetch origin claude/bold-cerf-qt04r9`,
   `git switch claude/bold-cerf-qt04r9`.
4. From the repo directory run `claude --teleport` and pick the session for
   this plan (or use "Open in → Terminal" on claude.ai/code to copy
   the exact command). Then say: "Resume the plan in
   code/specs/PRN00-print-stack-plan.md from phase 0."
5. Printer check before phase 2: plug in the QL-800, turn Editor Lite off,
   run `system_profiler SPUSBDataType | grep -A8 -i brother` to see vendor
   `0x04f9` and the product id.
