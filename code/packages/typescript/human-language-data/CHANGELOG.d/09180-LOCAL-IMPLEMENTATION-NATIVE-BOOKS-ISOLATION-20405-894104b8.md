### Local implementation: native Books isolation (#20405)

The canonical Linux compile driver stages tracked public book inputs and runs
SVG conversion and latexmk/XeTeX/xdvipdfmx in Bubblewrap namespaces with a private
filesystem, cleared environment and no host network. Shared fonts/TeX and the
trusted rc are read-only. Only regular, validated generated PDF/log artifacts
may be exported; tracked or linked destinations are refused. Missing isolation
fails closed. Non-Linux behavior carries an explicit limitation notice.

Local validation: 18 unit tests, 92% statement/branch coverage combined; seven
real native controls including an invisible external PDF-stream sentinel,
ordinary PDF/SVG generation, read-only resources, credentials/host-network
refusal and child termination on timeout; all 14 existing compile guards.
Four of five existing native TeX policy/layout tests pass; the bilingual test
is blocked by this environment's absent system `bidi.sty`. Full-corpus and
unchanged-warning validation remain required before delivery. No CI run or
remote branch was created while CI is backlogged.
