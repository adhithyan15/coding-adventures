---
category: Testing & coverage
---

# A text-drawing inventory must require repeated structure, not punctuation in prose

**What went wrong.** The first ASCII candidate heuristic counted hyphens as box
characters and counted `>` alone as an arrow. In a repository scan this turned
ordinary paragraphs and command examples into hundreds of thousands of false
diagram candidates.

**Fix.** Require repeated box-edge patterns on multiple lines and a complete
arrow token. Keep tables, transcripts and fenced code as explicit exclusions,
and add negative fixtures for prose-heavy dashes and prompt-like lines before
running the full repository scan.
