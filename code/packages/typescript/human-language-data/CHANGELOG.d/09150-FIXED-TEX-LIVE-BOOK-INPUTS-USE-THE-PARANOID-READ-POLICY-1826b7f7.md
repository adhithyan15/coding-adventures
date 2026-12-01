### Fixed - TeX Live book inputs use the paranoid read policy

- Pin and export openin_any=p in the shared book driver, overriding an ambient permissive value while retaining the existing shell-escape, write and tree-hygiene controls.
- Select the fixed book.tex entrypoint through the trusted latexmk rc so isolated generated inputs remain usable without allowing arbitrary absolute reads.
- Replace parent-relative shared TeX inputs in all 23 preambles with basename lookup through the exact shared search directory. Validate that root and refuse all nested symlinks independently of CI hygiene; add local-driver regressions.
- Add a real TeX Live/PDF sentinel suite for absolute paths, parent traversal and dotfiles, with a working permissive control and explicit refusal observation. Wire it into Books CI and change detection; declare poppler-utils for PDF text inspection.
- Record the ordered security and general Books completion backlogs, specifications and the invocation compatibility lesson. All-book and hosted required checks remain part of acceptance.

- Correct bidi's deferred chapter-number width reset and trailing table-ending space without replacing its RTL/footnote logic or muting warnings (#20410). Add a real production-driver bilingual contents/table regression; native PDF-stream isolation remains separately required by #20405.

- Give wrapped chapter-contents titles finite outer-edge flexibility while retaining aligned page numbers, and select real bold/bold-oblique Latin Modern Mono companions in Spanish. Add the four observed long contents titles to the native fixture; all warning thresholds and baselines remain unchanged.

- Preserve existing ragged-right contents glue by matching the full plain assignment. Exercise the actual Japanese, Marwadi and Punjabi macros in native PDFs; the regression fails in all three before correction and passes after it.

- Keep the long-nasal-vowel typography gate effective after basename migration: match the active canonical import, reject comment-only and obsolete-path witnesses, and retain hyperref ordering and later Unicode-override checks.
