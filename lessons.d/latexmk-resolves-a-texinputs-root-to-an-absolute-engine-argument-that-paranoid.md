---
category: Security boundaries
---

# latexmk resolves a TEXINPUTS root to an absolute engine argument that paranoid openin refuses

The first BS01 candidate set `openin_any=p` and passed the three native sentinel
controls, but failed the existing isolated-generated-input guard. latexmk found
`book.tex` through `TEXINPUTS`, resolved it to an absolute temporary path, and
passed that absolute argument to XeLaTeX. Paranoid input policy correctly
rejected it. Installed-package lookup itself was not the failure.

Keep the read boundary. The dedicated Books rc can invoke the fixed trusted
`\input{book.tex}` entrypoint instead of substituting latexmk's absolute `%S`;
`%O` still carries its engine flags and recorder options. That lets kpathsea
search the approved generated-input path without granting arbitrary absolute
reads or broadening `TEXMFOUTPUT`. Every caller of this rc must continue to
build the same fixed book entrypoint.

Run both the native sentinel suite and the existing isolated-materialization
guard before the expensive all-book compile. A successful refusal fixture
proves the bad input is blocked; it does not prove the supported invocation
still works. TeX may also refuse a read and exit zero, so inspect the actual
read/PDF outcome instead of assuming failure status is the control.
