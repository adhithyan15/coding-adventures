# Shared audit checklist (VER standards applied to Mosaic)

Repo: /home/user/coding-adventures (read-only for you: do NOT edit, commit, or write to GitHub).
Context: Mosaic (a UI language + compiler + many native backends + component
packages + apps) was built BEFORE the repo's Verified Shipping Program (VER00,
code/specs/VER00-verified-shipping-program.md; layer ladder in VER27). The owner
wants (a) a deep audit of Mosaic against VER standards and repo rules in
CLAUDE.md, and (b) to recast Mosaic as small, independently verified building
blocks that compose, leaf to root, into larger and larger UIs that provably work.

For every package in your scope, gather evidence (file:line, counts, commands
you ran) for:

1. Contract: is there a spec (code/specs/UI*.md, mosaic-*.md)? Does the code
   match it? Is the package's public surface small and explicit?
2. Size and cohesion: line counts of the biggest source files; god-files or
   god-functions; responsibilities that should be separate building blocks.
3. Layering: what it depends on (Cargo.toml / package.json / BUILD), whether
   any dependency points "up" or sideways, cycles, duplicated logic across
   sibling packages.
4. Evidence ladder (VER00 §3): unit tests (count, style), integration tests,
   property tests (in-repo PBT engine or other), fuzz targets, golden/snapshot
   tests, conformance corpora shared across implementations, microbenchmarks,
   any `.warrant` files, coverage config/thresholds. Note E6 (real-platform UI
   tests) where relevant.
5. Capabilities (CLAUDE.md rules 16-19, VER00 §8): is there a
   required_capabilities.json (which schema)? Does reusable library code touch
   host services directly (std::fs, std::env, std::process, clocks, rand,
   network, stdout/stderr, FFI) instead of receiving injected narrow
   interfaces? Distinguish library crates from application/CLI boundaries.
6. Robustness on untrusted input: recursion depth limits, input size limits,
   panics/unwrap/expect/indexing reachable from input, quadratic behaviour,
   unbounded allocation. `unsafe` blocks and FFI with/without SAFETY notes.
7. Monkey patching in tests (CLAUDE.md rule 20), global mutable state.
8. Error model: typed diagnostics with positions vs stringly errors vs panics;
   silent drops/degradations.
9. Docs hygiene: README, CHANGELOG(.d), BUILD present; literate style.

Prefer measuring over guessing (wc -l, grep -c, rg). Sample deeply where the
scope is large, and say what you sampled. Distinguish "verified absent" from
"did not check".

Output: write a DETAILED report (as long as needed, with evidence) to the
file path given in your task, then return a CONCISE summary (<= 900 words):
top findings ranked by severity, a per-package scorecard table (one line per
package: tests / property / fuzz / caps manifest / host-API violations /
biggest file LOC / notable risk), and your proposed decomposition into
building blocks for your scope (which small blocks, what contract each one
should carry, which order to verify them in, leaf first).
