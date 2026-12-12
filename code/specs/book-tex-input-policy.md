# Books TeX input policy (BS01)

Parent: #12753. Queue: `human-language-books-security-backlog.md`.

## Problem and boundary

The shared book compile driver disables shell escape and restricts writes, but
TeX Live's default `openin_any=a` permits a chapter to read an absolute runner
file and typeset it into `book.pdf`. No shell command is needed. Artifact upload
is already enough to disclose the file; separating the main-only publisher does
not replace the input boundary.

Set and export `openin_any=p` in `check-book-compile.sh`, beside the existing
write policy. An ambient permissive value must not override the reviewed
driver. Preserve the existing safe latexmk rc, shell-escape setting, symlink
checks, isolated generated roots, strict no-skip behavior and compiled manifest.
The generated root remains discoverable through the track-specific `TEXINPUTS`
entry, with the distribution's standard package search path retained.

The compatibility probe exposed a required invocation change: latexmk resolves
the searched entrypoint to an absolute filename before invoking XeLaTeX. That
argument is correctly rejected under `p`. The trusted rc must therefore select
the fixed `book.tex` entrypoint through a literal `\input{book.tex}` command,
retaining `%O` for latexmk's engine options. Every caller of this dedicated rc
builds that same fixed entrypoint. Do not weaken `openin_any` or set a broader
`TEXMFOUTPUT` exemption to make the absolute engine argument work.

The real corpus also uses parent-relative `\input{../../_shared/...}`
references, which `p` rejects. Change those authored preambles to request the
shared files by basename, and append the exact non-recursive `_shared`
directory to the trusted driver's package search roots. Before exposure, reject
a symlinked shared root, escaped resolution, nested symlinks and scan errors;
the local driver must provide this guard independently of CI hygiene. Do not add a recursive
repository root or an exemption for arbitrary parent paths. Preserve the
track-specific generated root first and the ordinary default package search.
Vendored font loading is a separate XeTeX reader and remains unchanged; this
work claims the kpathsea `\openin` boundary, not a general native-reader sandbox.

This is TeX Live/kpathsea input policy, not a filesystem/container sandbox.
It does not establish a MiKTeX policy or protect librsvg's independent reader;
BS02 owns the SVG converter boundary; the independently reproduced native PDF
stream reader is tracked as #20405 / BS06 and requires process isolation. No publishing credentials are added here.

## Test contract

Use fresh, isolated static fixtures and only harmless, test-owned sentinels.
Never read actual runner secrets. The suite requires real TeX Live and PDF
text extraction; missing prerequisites are a failure in its CI invocation.

1. A direct, explicitly permissive XeLaTeX control must open and typeset the
   sentinel. This proves the path, permissions and fixture can actually leak.
2. Invoke the real production driver on the equivalent fresh book with ambient
   `openin_any=a`; the driver must replace it with `p`. Test absolute paths,
   parent traversal and dotfiles independently.
3. TeX may return success after refusing `openin`, so require an explicit
   refusal outcome and absence of sentinel content in the produced PDF. A
   failed compile by itself is not proof of the intended security control.
4. An ordinary in-book input and installed LaTeX package must remain usable.
5. Keep the existing hostile-input and Bash compatibility suites passing.
6. Wire the real suite into the Books build after toolchain installation and
   include its exact path in push/change detection. A test-only change must
   trigger the gate that runs the test.

The fixtures must not reuse an earlier permissive PDF/aux database as a
restricted result. The real driver, rather than a duplicated test invocation,
is the restricted arm so removing its policy breaks the regression.

Static typography witnesses must follow the same basename-import contract.
The long-nasal-vowel gate must recognize an active `\input{nasal-macron.tex}`
line rather than searching for the removed `_shared/` path spelling. Preserve
its corpus-derived carrier set, hyperref-before-input ordering, later Unicode
override refusal and exact U+0303 source checks. A working canonical import and
a missing/comment-only counterexample must distinguish real inclusion from a
filename mentioned in prose. This corrects the current-head CI witness; it
does not change a preamble, rendering macro or warning budget.

## Real-corpus acceptance

Run the TypeScript materializer on the selected source, then the real
`check-book-compile.sh --strict --manifest=...` for every registered track.
Require 23 compiled tracks, no skip/failure, distinct manifest identities and
the unchanged warning-baseline scan. Keep real compiler logs; report any
missing tool, package, font or transport as unverified rather than passing.

Only after real refusal controls and all-book compatibility pass may the PR
describe #12753 as fixed. Hosted required checks must validate its final head
before merge; rerun/review after source changes or conflict resolution.

Full-corpus warning acceptance exposed a pre-existing bidi adaptation interaction on the local native toolchain. The bounded prerequisite is specified in `book-bidi-layout-compatibility.md`; it must preserve the unchanged warning baseline and the read controls.
