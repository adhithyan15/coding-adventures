---
category: CI & GitHub Actions
---

# bidi and the LaTeX base need compatible distribution versions

A missing `bidi.sty` initially led to a user-level install from the frozen TeX
Live 2025 archive. Its bidi 26.01.08 loaded successfully but failed the real
bilingual table fixture: `UseMathForPositioningText` was undefined in this
machine's older LaTeX/array libraries. The installed Debian TeX base was
`2024.20250309-1`; that same distribution's Arabic package provides bidi 25.2.2,
which passed all five native policy/layout tests and the actual Arabic book.
Install coherent distribution packages, log their versions, and retain a real
bilingual compile control. `kpsewhich bidi.sty` alone proves discovery, not
compatibility. Ubuntu CI also checks that the resolved file belongs to the
installed Arabic package, so a newer user-tree overlay cannot mask it.
