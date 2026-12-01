#!/usr/bin/env bash
# Execute check-book-compile.sh's hostile-input guards against real hostile
# input.
#
# WHY THIS EXISTS
# ---------------
# Two of the script's guards are security controls, and neither had ever been
# observed refusing anything:
#
#   1. `<track>/book/book.pdf` is a symlink. XeLaTeX opens that path for
#      WRITING, so the compile writes THROUGH the link onto whatever it names;
#      and anything that later publishes `book.pdf` reads back out through it.
#      A committed `book.pdf -> ../../../../.git/config` is the shape that
#      matters.
#
#   2. `<track>/book/` with no `book.tex`. The script skips such a directory, so
#      it must not appear in `--manifest` — otherwise a pull request adding
#      nothing but an attacker-authored `book.pdf` gets that file published as
#      though it were a compiled book.
#
# Both were argued to be correct by reading them, and by noting that the
# adjacent `figures/*.pdf` symlink guard has the same shape. That reasoning is
# not good enough and has been wrong in this repository before: a sibling being
# correct is not evidence about this line. So these run the real script against
# a real symlink and assert the real refusal.
#
# WHY IT SKIPS ON WINDOWS
# -----------------------
# Creating a native symlink needs elevation or Developer Mode, which the
# authoring box has neither of. Rather than fake it — a fake symlink would test
# nothing, and a test that silently tests nothing is worse than no test — the
# suite SKIPS with a printed reason and a zero exit. CI runs on Linux, where the
# symlink is real and the guard is genuinely exercised on every run.
#
# Usage:  bash code/scripts/tests/test-check-book-compile-guards.sh

set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd -P)"
SCRIPT="$ROOT/code/scripts/check-book-compile.sh"

# `--book-root` is gated so a normal invocation cannot reach it by accident.
# This suite is the reason the seam exists, so it opts in explicitly.
#
# The fixtures below are built from static heredocs and must stay that way. If
# they are ever parameterised from repository data, this flag becomes a route to
# compiling unlinted content from outside the book tree.
export CHECK_BOOK_COMPILE_SELF_TEST=1

PASS=0
FAIL=0

ok()   { printf 'ok   %s\n' "$1"; PASS=$((PASS + 1)); }
bad()  { printf 'FAIL %s\n     %s\n' "$1" "$2"; FAIL=$((FAIL + 1)); }

command -v latexmk >/dev/null 2>&1 || {
  echo "SKIP: latexmk is not on PATH; check-book-compile.sh exits before reaching any guard."
  exit 0
}

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# ---------------------------------------------------------------------------
# 0. The script is executable.
#
# It documents its own usage as `./code/scripts/check-book-compile.sh`, and
# shipped mode 100644 — so on a fresh Linux or macOS clone the documented
# invocation died with "Permission denied" (exit 126). Windows does not model
# the bit, so nobody authoring there could see it, and CI called the script as
# `bash code/scripts/...` which works either way. This suite found it only
# because it runs the script the way the docs tell a human to.
#
# Asserted rather than worked around: invoking via `bash "$SCRIPT"` below would
# have made the suite pass while leaving the documented command broken.
# ---------------------------------------------------------------------------
# The GIT INDEX mode is the thing that ships, and it is checkable everywhere.
# A filesystem `-x` test would be vacuous on Windows, which does not model the
# bit and reports every readable file as executable — so the one platform most
# likely to introduce this bug is the one that could never detect it.
git_mode="$(git -C "$ROOT" ls-files -s -- "$SCRIPT" 2>/dev/null | awk '{print $1}')"
if [ -z "$git_mode" ]; then
  echo "SKIP check-book-compile.sh is executable (not a git checkout)"
elif [ "$git_mode" = "100755" ]; then
  ok "check-book-compile.sh is executable in the index (100755)"
else
  bad "check-book-compile.sh is executable in the index" \
      "index mode is $git_mode; the documented './code/scripts/check-book-compile.sh' will fail with exit 126 on a fresh Linux or macOS clone"
fi

# ---------------------------------------------------------------------------
# 1. A symlinked book.pdf is refused, and its target is left alone.
#
# Scoped skip: only THIS test needs a symlink. Test 2 below runs everywhere, so
# a Windows run still exercises something rather than reporting a blanket SKIP
# and verifying nothing.
# ---------------------------------------------------------------------------
# Decide by trying, not by guessing from `$OSTYPE` — Git Bash reports `msys`
# whether or not Developer Mode is on.
if ln -s "$TMP/nowhere" "$TMP/probe" 2>/dev/null && [ -L "$TMP/probe" ]; then
  rm -f "$TMP/probe"

  BOOKS="$TMP/books"
  mkdir -p "$BOOKS/faketrack/book"
  cat > "$BOOKS/faketrack/book/book.tex" <<'TEX'
\documentclass{article}
\begin{document}Hello.\end{document}
TEX

  SENTINEL="$TMP/sentinel-must-not-be-touched.txt"
  printf 'original contents\n' > "$SENTINEL"
  ln -s "$SENTINEL" "$BOOKS/faketrack/book/book.pdf"

  out="$("$SCRIPT" --strict --book-root="$BOOKS" --manifest="$TMP/m1.txt" 2>&1)"
  status=$?

  # Two guards can catch this: the whole-directory `find -type l` sweep, which
  # fires first, and the narrower `[ -L "$dir/book.pdf" ]`. Either is a correct
  # refusal, so assert on the outcome rather than on which one won the race —
  # otherwise reordering the guards breaks the test without breaking the code.
  case "$status:$out" in
    0:*) bad "symlinked book.pdf is refused" "exit status was 0; no guard fired" ;;
    *symlink*book.pdf*|*book.pdf*symlink*)
      ok "symlinked book.pdf is refused (exit $status)" ;;
    *) bad "symlinked book.pdf is refused" "no symlink message. exit=$status output: $out" ;;
  esac

  if [ "$(cat "$SENTINEL")" = "original contents" ]; then
    ok "the symlink target was not written through"
  else
    bad "the symlink target was not written through" \
        "sentinel now reads: $(cat "$SENTINEL")"
  fi

  if [ -s "$TMP/m1.txt" ]; then
    bad "a refused track is absent from the manifest" \
        "manifest is non-empty: $(cat "$TMP/m1.txt")"
  else
    ok "a refused track is absent from the manifest"
  fi

  # 1b. The case the narrow filename guards MISS, and the reason the sweep
  # exists. `book.aux` is one of nine files a XeLaTeX run writes into this
  # directory, and `openout_any=p` follows a link for every one of them — it
  # vets the name, then opens it. Before the sweep, only `book.pdf` and
  # `figures/*.pdf` were guarded, so this was an arbitrary write as the build
  # user for anyone running the script locally.
  BOOKS_AUX="$TMP/books-aux"
  mkdir -p "$BOOKS_AUX/auxtrack/book"
  cat > "$BOOKS_AUX/auxtrack/book/book.tex" <<'TEX'
\documentclass{article}
\begin{document}Hello.\end{document}
TEX
  AUX_SENTINEL="$TMP/aux-sentinel.txt"
  printf 'original aux sentinel\n' > "$AUX_SENTINEL"
  ln -s "$AUX_SENTINEL" "$BOOKS_AUX/auxtrack/book/book.aux"

  out_aux="$("$SCRIPT" --strict --book-root="$BOOKS_AUX" --manifest="$TMP/m1b.txt" 2>&1)"
  status_aux=$?

  if [ "$status_aux" -ne 0 ] && printf '%s' "$out_aux" | grep -q 'symlink'; then
    ok "a symlinked book.aux is refused (the filename guards alone would miss it)"
  else
    bad "a symlinked book.aux is refused (the filename guards alone would miss it)" \
        "exit=$status_aux output: $out_aux"
  fi

  if [ "$(cat "$AUX_SENTINEL")" = "original aux sentinel" ]; then
    ok "the book.aux symlink target was not written through"
  else
    bad "the book.aux symlink target was not written through" \
        "sentinel now reads: $(cat "$AUX_SENTINEL")"
  fi
else
  rm -f "$TMP/probe"
  # See the matching note in test_check_book_tree_hygiene.py. A skip is correct
  # on a box that cannot create symlinks and is a silent hole on the runner
  # where this is the test that matters, so CI sets REQUIRE_SYMLINK_TESTS=1 and
  # the skip becomes a failure. Nothing else asserts the probe succeeded there.
  if [ "${REQUIRE_SYMLINK_TESTS:-}" = "1" ]; then
    bad "symlinked book.pdf is refused" \
        "REQUIRE_SYMLINK_TESTS=1 but this filesystem cannot create symlinks, so the guard was NOT exercised."
  else
    echo "SKIP symlinked book.pdf is refused"
    echo "     this filesystem cannot create symlinks (Windows without elevation or"
    echo "     Developer Mode); the guard is exercised on the Linux CI runner."
  fi
fi

# ---------------------------------------------------------------------------
# 2. A book directory with no book.tex never reaches the manifest, even though
#    it holds a book.pdf. This is the artifact-poisoning shape.
# ---------------------------------------------------------------------------
BOOKS2="$TMP/books2"
mkdir -p "$BOOKS2/realtrack/book" "$BOOKS2/planted/book"
cat > "$BOOKS2/realtrack/book/book.tex" <<'TEX'
\documentclass{article}
\begin{document}Hello.\end{document}
TEX
printf 'NOT-A-REAL-BOOK-attacker-authored\n' > "$BOOKS2/planted/book/book.pdf"

out2="$("$SCRIPT" --strict --book-root="$BOOKS2" --manifest="$TMP/m2.txt" 2>&1)"
status2=$?

if [ "$status2" -ne 0 ]; then
  bad "the planted directory does not break the run" \
      "exit=$status2 output: $out2"
else
  ok "the planted directory does not break the run"
fi

if grep -q 'planted' "$TMP/m2.txt" 2>/dev/null; then
  bad "a book.pdf with no book.tex stays out of the manifest" \
      "manifest contains it: $(cat "$TMP/m2.txt")"
else
  ok "a book.pdf with no book.tex stays out of the manifest"
fi

if grep -q 'realtrack' "$TMP/m2.txt" 2>/dev/null; then
  ok "the genuine track is still recorded"
else
  bad "the genuine track is still recorded" \
      "manifest: $(cat "$TMP/m2.txt" 2>/dev/null)"
fi

# ---------------------------------------------------------------------------
# 3. Compile-only generated TeX is found outside the book tree, and the isolated
#    root is removed after the compile. The materializer is a static fixture;
#    no repository data is used to construct executable JavaScript here.
# ---------------------------------------------------------------------------
BOOKS3="$TMP/books3"
TEMP3="$TMP/compile-temp"
mkdir -p "$BOOKS3/realtrack/book" "$BOOKS3/_shared" "$TEMP3"
printf 'Shared fixture input.\n' > "$BOOKS3/_shared/static-shared.tex"

MATERIALIZER3="$TMP/static-materializer.mjs"
cat > "$MATERIALIZER3" <<'JS'
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const prefix = "--materialize-compile-inputs=";
const argument = process.argv[2] ?? "";
if (!argument.startsWith(prefix)) process.exit(2);
const root = argument.slice(prefix.length);
const book = join(root, "realtrack", "book");
mkdirSync(join(book, "chapters"), { recursive: true });
writeFileSync(join(book, "book.tex"), `\\documentclass{article}
\\input{chapter-modalities}
\\begin{document}
Hello from an isolated generated root.
\\input{static-shared.tex}
\\input{chapters/appendix-glossary}
\\input{chapters/appendix-answer-key}
\\input{chapters/appendix-index}
\\end{document}
`, "utf8");
for (const relative of [
  "chapter-modalities.tex",
  "chapters/appendix-glossary.tex",
  "chapters/appendix-answer-key.tex",
  "chapters/appendix-index.tex",
]) {
  writeFileSync(join(book, relative), "% static compile-only test input\n", "utf8");
}
JS

out3="$(TMPDIR="$TEMP3" CHECK_BOOK_COMPILE_MATERIALIZER="$MATERIALIZER3" \
  "$SCRIPT" --strict --book-root="$BOOKS3" --manifest="$TMP/m3.txt" 2>&1)"
status3=$?

if [ "$status3" -eq 0 ] && grep -q 'realtrack' "$TMP/m3.txt" 2>/dev/null; then
  ok "a book resolves generated inputs from the isolated compile tree"
else
  bad "a book resolves generated inputs from the isolated compile tree" \
      "exit=$status3 manifest=$(cat "$TMP/m3.txt" 2>/dev/null) output: $out3"
fi

if [ ! -e "$BOOKS3/realtrack/book/chapter-modalities.tex" ] && \
   [ ! -e "$BOOKS3/realtrack/book/book.tex" ] && \
   [ ! -e "$BOOKS3/realtrack/book/chapters/appendix-glossary.tex" ] && \
   [ ! -e "$BOOKS3/realtrack/book/chapters/appendix-answer-key.tex" ] && \
   [ ! -e "$BOOKS3/realtrack/book/chapters/appendix-index.tex" ]; then
  ok "materialization leaves the source book tree untouched, including book.tex"
else
  bad "materialization leaves the source book tree untouched" \
      "a generated compile input was written into the source book directory"
fi

if [ -z "$(/usr/bin/find "$TEMP3" -mindepth 1 -print -quit 2>/dev/null)" ]; then
  ok "the isolated compile-input root is cleaned after the run"
else
  bad "the isolated compile-input root is cleaned after the run" \
      "temporary residue: $(/usr/bin/find "$TEMP3" -mindepth 1 -print 2>/dev/null)"
fi

# Shared TEXINPUTS is another read surface, outside each track's book sweep.
# Keep links harmless and test-owned; refusal must happen in the local driver,
# without relying on CI's separate whole-tree lint.
mkdir -p "$BOOKS3/_shared/nested" "$TMP/outside-shared"
printf 'TEST-OWNED-SHARED-SENTINEL\n' > "$TMP/outside-shared/sentinel.tex"
if ln -s "$TMP/outside-shared/sentinel.tex" "$BOOKS3/_shared/nested/link.tex" 2>/dev/null; then
  out4="$(CHECK_BOOK_COMPILE_MATERIALIZER="$MATERIALIZER3" \
    "$SCRIPT" --strict --book-root="$BOOKS3" --manifest="$TMP/m4.txt" 2>&1)"
  status4=$?
  if [ "$status4" -ne 0 ] && [ ! -s "$TMP/m4.txt" ] && \
      printf '%s' "$out4" | grep -q 'shared.*symlink'; then
    ok "nested shared-file symlinks are refused before compilation"
  else
    bad "nested shared-file symlinks are refused before compilation" "exit=$status4 output: $out4"
  fi
  # Rename the real directory aside, preserving it and the test-owned link.
  mv "$BOOKS3/_shared" "$BOOKS3/saved-shared"
  ln -s "$TMP/outside-shared" "$BOOKS3/_shared"
  out5="$(CHECK_BOOK_COMPILE_MATERIALIZER="$MATERIALIZER3" \
    "$SCRIPT" --strict --book-root="$BOOKS3" --manifest="$TMP/m5.txt" 2>&1)"
  status5=$?
  if [ "$status5" -ne 0 ] && [ ! -s "$TMP/m5.txt" ] && \
      printf '%s' "$out5" | grep -q 'shared.*symlink'; then
    ok "a symlinked shared search directory is refused before compilation"
  else
    bad "a symlinked shared search directory is refused before compilation" "exit=$status5 output: $out5"
  fi
else
  echo "SKIP shared-link fixtures: symlink creation unavailable (Linux CI exercises these guards)."
fi

# ---------------------------------------------------------------------------
printf '\npassed %d, failed %d\n' "$PASS" "$FAIL"
[ "$FAIL" = 0 ] || exit 1
