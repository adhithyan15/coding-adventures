# Zenodo `v1` Priority Deposit & Two-Paper Roadmap Guide

This directory (`code/specs/papers/warrant-constraint-vm-v1/`) contains the complete, reproducible Zenodo `v1.0.0` flagship technical report bundle and proving experiments for **`VER39`**:

- **`warrant-constraint-vm-tr-v1.pdf`** — Compiled publication-ready technical report PDF (CC BY 4.0).
- **`main.tex`** & **`references.bib`** — Full LaTeX manuscript source and BibTeX bibliography.
- **`Makefile`** — Reproducible single-command build (`make` compiles into `out/` and copies `out/main.pdf` to `warrant-constraint-vm-tr-v1.pdf`; never creates a `build/` directory).
- **`.zenodo.json`** — Machine-readable Zenodo deposit metadata (title, creator, CC BY 4.0 license, abstract HTML, keywords, version `1.0.0`).
- **`CITATION.cff`** — Standard Citation File Format metadata.
- **`experiments/`** — Reproducible `E1`–`E5` proving harness (`run_all_experiments.py`, `run_ts_experiments.mjs`), raw JSON measurements (`results.json`), and formatted tables (`RESULTS.md`).

---

## 1. Rebuilding the Manuscript and Re-Running Experiments Locally

From this directory (`code/specs/papers/warrant-constraint-vm-v1/`):

```sh
# 1. Re-run all 5 proving experiments (TypeScript, Rust --release, Go, Python 3.14, Dart)
/opt/homebrew/bin/python3 experiments/run_all_experiments.py

# 2. Rebuild warrant-constraint-vm-tr-v1.pdf via latexmk
make
```

---

## 2. Three-Minute Manual Zenodo Priority Flag Upload (`v1.0.0`)

Zenodo issues a permanent, timestamped **Version DOI** (e.g., `10.5281/zenodo.<id>`) and an evergreen **Concept DOI** that resolves to the latest version while keeping `v1.0.0` immutable forever.

1. **Open New Upload:** Sign in to [https://zenodo.org](https://zenodo.org) and click **New upload** (`https://zenodo.org/uploads/new`).
2. **Attach Files:**
   - Drag and drop **`warrant-constraint-vm-tr-v1.pdf`** as the primary previewable document (set it as the default preview file).
   - *(Optional companion archive)* To archive the standalone proving slice alongside the PDF, generate a clean git archive of the vertical slice without untracked intermediates:
     ```sh
     git archive --format=zip --output=/tmp/warrant-constraint-vm-v1-artifact.zip HEAD \
       code/specs/VER39-capability-projected-views-certificates-and-cvm-pilot.md \
       code/specs/contracts/filesystem \
       code/specs/papers/warrant-constraint-vm-v1 \
       code/packages/rust/constraint-core \
       code/packages/rust/constraint-instructions \
       code/packages/rust/constraint-engine \
       code/packages/rust/constraint-vm \
       code/packages/typescript/filesystem-contracts \
       code/packages/typescript/filesystem-test-kit \
       code/packages/typescript/filesystem-memory-implementation \
       code/packages/typescript/note-index \
       code/packages/typescript/note-index-composition
     ```
     Upload `/tmp/warrant-constraint-vm-v1-artifact.zip` as the secondary file (and note in the description that manuscript text is **CC BY 4.0** while source code is **MIT**).
3. **Populate Metadata (Copy Directly from `.zenodo.json`):**
   - **Resource type:** `Publication` -> `Technical note` / `Report`
   - **Title:** `Compositional Package Verification via Capability-Projected Interface Contracts, Hyrum-Shattering Test Kits, and an Embeddable Certifying Constraint Virtual Machine`
   - **Publication date:** `2027-01-01`
   - **Creators:** `Rajasekaran, Adhithya` — Affiliation: `Independent Researcher` (link your ORCID if desired).
   - **Description:** Paste the description from `.zenodo.json`.
   - **Version:** `1.0.0`
   - **License:** `Creative Commons Attribution 4.0 International (CC-BY-4.0)`
   - **Keywords:** Add the 12 keywords listed in `.zenodo.json`.
4. **Reserve DOI & Publish:**
   - Click **Get a DOI now!** if you wish to paste the assigned `10.5281/zenodo.<id>` string into `CITATION.cff` before publishing, or click **Publish** immediately to mint both the `v1.0.0` DOI and Concept DOI.

---

## 3. Double-Blind Conference Hygiene for Downstream Papers 1 and 2

Because ACM/IEEE/USENIX venues (OOPSLA, ICSE, FSE, USENIX Security, TACAS, FMCAD, CAV) permit non-peer-reviewed archival preprints on Zenodo/arXiv under double-blind review **provided the conference submission uses a distinct title and anonymized prose**:

- **Keep this Zenodo `v1` title strictly for the unified technical report.**
- **Conference Paper 1 (SE / PL / Security — OOPSLA, ICSE, FSE, USENIX Security):** Use a distinct working title (e.g., *"Shattering Hyrum's Law with Capability-Sliced Behavioral Contracts and Sub-Millisecond Compositional Certificates"*), expand to multi-contract and multi-language code generation (`VER37`), and cite the Zenodo `v1` report in the third person during double-blind review if referenced.
- **Conference Paper 2 (FM / Solver Architecture — TACAS, FMCAD, CAV, CP):** Use a distinct working title (e.g., *"An Embeddable Certifying Constraint Virtual Machine with Polyglot Proof Replay"*), expand with the compact binary `.cvm` bytecode encoding, EUF + Nelson-Oppen equality sharing, and SMT-COMP comparisons (`VER34`), and keep solver-internals benchmarks independent of Paper 1.
