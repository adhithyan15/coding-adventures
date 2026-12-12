#!/usr/bin/env bash
# Compile the Human Languages books with XeLaTeX, and fail if any of them break.
#
# WHY THIS EXISTS
# ---------------
# Nothing else checks that the generated LaTeX actually COMPILES. `check:books`
# proves the .tex files match their generator byte for byte, and the hash
# ledgers prove they match their lessons — but a file can be perfectly derived,
# perfectly hashed, and still be invalid TeX.
#
# That is not hypothetical. `src/book.ts`'s escape map was once found to be
# missing an entry for `ǵ`, which is exactly the class of bug only a compiler
# catches: a lesson adds one character nobody has typed before, the generator
# emits it unescaped, every hash agrees, and the book stops building.
#
# WHY IT IS NOT IN `vitest run`
# -----------------------------
# Compiling all 23 books takes roughly 100 seconds (HL-C213), which is far too
# slow for the default unit-test path that people run on every save. So this is
# a separate, opt-in script. It is deliberately NOT wired into `npm test`.
#
#   ./code/scripts/check-book-compile.sh                # every track
#   ./code/scripts/check-book-compile.sh spanish german  # only these
#
# THE FIGURE PREREQUISITE
# -----------------------
# Chapters reference figures as `.pdf`, but only the `.svg` is committed —
# `<track>/book/build.sh` converts them with `rsvg-convert` at build time. That
# conversion is a genuine prerequisite, not an optional nicety: without the PDF,
# XeLaTeX fails on a missing graphic and the whole compile is red for a reason
# that has nothing to do with the LaTeX under test.
#
# So when no converter is on PATH this script SKIPS the affected tracks with a
# clear message and a zero exit, rather than reporting a failure it cannot
# distinguish from a real one. Tracks with no figures still compile and are
# still gated — which on this corpus is most of them.
#
# Install `librsvg2-bin` (Linux), `librsvg` (brew), or Inkscape to get full
# coverage.
#
# `--strict`: A SKIP IS NOT A PASS
# --------------------------------
# The lenient behaviour above is right for a laptop and wrong for a gate. "I
# could not verify this track" and "I verified this track and it is fine" are
# different answers, and collapsing them means a CI job can report success
# having compiled nothing at all — which is exactly what this script did when it
# was first wired into CI on a runner without `rsvg-convert`:
#
#     compiled 0, skipped 1, failed 0        # exit 0
#
# So `--strict` turns every "could not determine" into a failure that names the
# missing dependency, and additionally fails when the run verified zero books.
# CI passes `--strict`. Local runs stay lenient, and say so in their own output
# so a local pass is never mistaken for a CI-grade pass.
#
#   ./code/scripts/check-book-compile.sh --strict            # every track, gate mode
#   ./code/scripts/check-book-compile.sh --strict spanish    # one track, gate mode
#
# `--manifest=FILE`: WHAT THIS RUN ACTUALLY COMPILED
# --------------------------------------------------
# Anything downstream that publishes a `book.pdf` must know which ones this run
# produced. Re-deriving that list with a second `find` is not the same question
# and gets a different answer: production entrypoints are generated into the
# isolated compile tree, so a `find -type d -name book` would happily hand a
# source directory with no projected root to whatever collects the results.
#
# So the compile records what it compiled, and the consumer reads that. One
# writer, one reader, no second opinion to disagree with.

set -uo pipefail

STRICT=0
MANIFEST=""
BOOK_ROOT=""
WANTED=()
WANTED_COUNT=0
for arg in "$@"; do
  case "$arg" in
    --strict) STRICT=1 ;;
    # An empty value is a mistake, not a request to disable the manifest. A
    # caller writing `--manifest="$SOME_UNSET_VAR"` means to get a manifest and
    # would otherwise get a silent no-op, and then a downstream step reading an
    # empty file.
    --manifest=) echo "--manifest= requires a path" >&2; exit 2 ;;
    --manifest=*) MANIFEST="${arg#--manifest=}" ;;
    # A test seam, and only that. `tests/test-check-book-compile-guards.sh`
    # points this at a throwaway tree so the symlink and no-`book.tex` guards can
    # be exercised against real hostile input without planting anything in the
    # corpus. The containment check below still applies — it just compares
    # against whichever root was named, so overriding it moves the fence rather
    # than removing it.
    #
    # Gated behind an environment variable so it cannot be reached by accident
    # from a normal invocation. It costs nothing and keeps the seam obviously a
    # seam.
    #
    # Its safety rests on one property worth stating out loud: the guards test
    # builds its fixture from a static heredoc. If anyone later parameterises
    # that fixture from repository data, CI would be compiling unlinted content
    # from outside the book tree, and this flag becomes the way in. Keep the
    # fixture static.
    --book-root=)
      echo "--book-root= requires a path" >&2; exit 2 ;;
    --book-root=*)
      if [ "${CHECK_BOOK_COMPILE_SELF_TEST:-}" != "1" ]; then
        echo "--book-root is a test seam; set CHECK_BOOK_COMPILE_SELF_TEST=1 to use it." >&2
        exit 2
      fi
      BOOK_ROOT="${arg#--book-root=}" ;;
    -h|--help)
      sed -n '2,50p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0 ;;
    -*) echo "unknown option: $arg" >&2; exit 2 ;;
    *)  WANTED+=("$arg"); WANTED_COUNT=$((WANTED_COUNT + 1)) ;;
  esac
done

if [ -n "$MANIFEST" ]; then
  # Truncate up front. A stale manifest from a previous run is worse than none:
  # the consumer would publish books this run never looked at.
  : > "$MANIFEST" || { echo "cannot write manifest: $MANIFEST" >&2; exit 2; }
fi

# `pwd -P`, so the containment comparison below is between two fully-resolved
# paths. Comparing a resolved directory against an unresolved prefix would fail
# for every checkout that happens to sit under a symlink.
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)"
BOOKS="$ROOT/code/learning/human-languages"
RC="$ROOT/code/scripts/latexmk-safe.rc"
COMPILE_INPUT_ROOT=""
NATIVE_ROOT=""
NATIVE_STAGE=""
NATIVE_HELPER="$ROOT/code/scripts/book_native_sandbox.py"
SVG_POLICY="$ROOT/code/scripts/book_svg_policy.py"
NATIVE_ISOLATION=0
MATERIALIZE_COMPILE_INPUTS=1

# `--book-root` is resolved the same way, so the containment comparison stays a
# resolved-against-resolved test. The rc is deliberately NOT relocatable: it is
# always loaded from this repository's `code/scripts/`, never from the tree being
# compiled, which is the entire point of `-norc -r`.
if [ -n "$BOOK_ROOT" ]; then
  MATERIALIZE_COMPILE_INPUTS=0
  BOOKS="$(cd "$BOOK_ROOT" 2>/dev/null && pwd -P)" || {
    echo "--book-root does not exist or is not a directory: $BOOK_ROOT" >&2
    exit 2
  }
fi

# Stub-only Bash compatibility tests deliberately do not invoke native tools.
# An ambient bypass must never weaken a normal production invocation.
if [ "${CHECK_BOOK_COMPILE_NATIVE_TEST_BYPASS:-}" = 1 ]; then
  if [ "${CHECK_BOOK_COMPILE_SELF_TEST:-}" != 1 ] || [ -z "$BOOK_ROOT" ]; then
    echo "native test bypass requires CHECK_BOOK_COMPILE_SELF_TEST=1 and --book-root" >&2
    exit 2
  fi
elif [ "$(uname -s)" = Linux ]; then
  NATIVE_ISOLATION=1
  [ -x /usr/bin/python3 ] && [ -x /usr/bin/bwrap ] || {
    echo "CANNOT VERIFY: native Books isolation requires Python 3 and bubblewrap; no host fallback." >&2
    exit 2
  }
else
  echo "NOTE: Linux native filesystem isolation is unavailable on this platform." >&2
fi

# The guard suite can opt a static fixture into the same materialization path.
# Keep the override behind the existing self-test gate: a normal caller must
# never be able to redirect `node` to an arbitrary script by ambient state.
if [ -n "${CHECK_BOOK_COMPILE_MATERIALIZER:-}" ]; then
  if [ "${CHECK_BOOK_COMPILE_SELF_TEST:-}" != "1" ]; then
    echo "CHECK_BOOK_COMPILE_MATERIALIZER is a test seam; set CHECK_BOOK_COMPILE_SELF_TEST=1 to use it." >&2
    exit 2
  fi
  MATERIALIZE_COMPILE_INPUTS=1
fi

# Belt and braces for the rc.
#
# `latexmk-safe.rc` sets `$xelatex`, which is where `-xelatex` routes on latexmk
# >= ~4.55 (verified on 4.88). Older latexmk implemented `-xelatex` by
# overwriting `$pdflatex` instead, so `-no-shell-escape` would be silently
# dropped and shell escape would fall back to RESTRICTED -- a mode the rc's own
# comment rightly declines to treat as a boundary. Nothing detects that; the
# gate would go green either way.
#
# kpathsea reads `shell_escape` from the environment regardless of which latexmk
# variable is in play, so exporting it here does not depend on that difference.
# `-norc` is unaffected and remains the load-bearing control.
shell_escape=f
export shell_escape

# Pin the paranoid `\openout` policy rather than inheriting whatever the local
# distribution's `texmf.cnf` happens to say. TeX Live already ships `p`, so on a
# stock runner this changes nothing; it is here so the guarantee comes from this
# script rather than from a distro default that a future image bump could move.
#
# `p` refuses `\openout` to absolute paths, to anything reachable via `..`, and
# to dotfiles. The books only ever write `book.aux`, `book.log`, `book.pdf` and
# friends into the book directory, so nothing legitimate is lost.
#
# TEXMFOUTPUT is deliberately NOT set. It is not the same kind of knob: files
# under TEXMFOUTPUT are exempt from the paranoid check, so setting it WIDENS
# what TeX may touch. Leaving it unset keeps `p` at its most restrictive.
#
# Caveat recorded honestly: this was verified by reasoning and by TeX Live's
# documented default, not differentially on the authoring box — MiKTeX ignores
# the `openout_any` environment variable entirely (it blocks `../` writes under
# its own configuration, with `openout_any` set to `p`, `a`, or unset alike).
openout_any=p
export openout_any

# Pin the read side too. `\openin` / `\read` do not need shell escape: under
# TeX Live's default `a`, a chapter can typeset any readable runner file into
# the uploaded PDF. Paranoid `p` refuses absolute, parent-traversal and dotfile
# reads while retaining the configured local/package search paths.
#
# The native policy suite observes both a permissive sentinel disclosure and
# this real driver's refusal, even when the caller exports `openin_any=a`.
# TeX may refuse a read and still exit zero, so the suite inspects PDF content
# and the explicit EOF/refusal outcome rather than assuming an error status.
# CI also compiles every real book, including isolated generated inputs, under
# this setting. MiKTeX does not implement this kpathsea environment boundary;
# this is a TeX Live control, not a cross-distribution filesystem sandbox.
openin_any=p
export openin_any

FAILED=0
COMPILED=0
SKIPPED=0
# Tracks that could not be verified, with the reason. Reported separately from
# FAILED because "broken" and "unknown" are different findings, and only
# `--strict` collapses the second into a non-zero exit.
UNVERIFIED=()
UNVERIFIED_COUNT=0

# One converter, whichever is present. `convert` is NOT probed: on Windows that
# name belongs to the NTFS filesystem conversion tool, and running it against an
# SVG would be an exciting way to lose an afternoon.
CONVERTER=""
if command -v rsvg-convert >/dev/null 2>&1; then
  CONVERTER="rsvg"
elif command -v inkscape >/dev/null 2>&1; then
  CONVERTER="inkscape"
elif command -v magick >/dev/null 2>&1; then
  CONVERTER="magick"
fi

svg_to_pdf() {
  # Every renderer receives the same static, bounded drawing grammar. Check
  # the actual input immediately before dispatch; do not sanitize its bytes.
  python3 "$SVG_POLICY" "$1" || return 1
  if [ "$NATIVE_ISOLATION" = 1 ]; then
    /usr/bin/python3 "$NATIVE_HELPER" figure --stage "$NATIVE_STAGE" --track "$track" \
      --converter "$CONVERTER" --figure "${1#"$dir/"}"
    return
  fi
  case "$CONVERTER" in
    rsvg)     rsvg-convert --format=pdf --output="$2" "$1" ;;
    inkscape) inkscape "$1" --export-type=pdf --export-filename="$2" ;;
    # `svg:` / `pdf:` pin the coder. Without them ImageMagick picks its decoder
    # from a `prefix:` in the FILENAME, so a committed `mvg:x.svg` or `msl:x.svg`
    # steers it into a scripting coder.
    magick)   magick svg:"$1" pdf:"$2" ;;
    *)        return 1 ;;
  esac
}

command -v latexmk >/dev/null 2>&1 || {
  echo "CANNOT VERIFY: latexmk is not on PATH, so no book was compiled." >&2
  echo "  install a TeX distribution (TeX Live: 'latexmk texlive-xetex'; MiKTeX on Windows)" >&2
  exit 2
}

# The assembled book root, chapter modalities, glossary, answer key, and index
# are deterministic compile inputs, not authored book content. Materialize them
# outside the repository so lesson tranches do not rewrite per-track generated
# presentation files, and remove the entire root on every ordinary exit.
# A SIGKILL can prevent any process cleanup; using the system temporary area
# still keeps that residue out of the checkout and out of Git.
cleanup_compile_inputs() {
  if [ -n "$COMPILE_INPUT_ROOT" ] && [ -d "$COMPILE_INPUT_ROOT" ]; then
    rm -rf -- "$COMPILE_INPUT_ROOT"
  fi
  if [ -n "$NATIVE_ROOT" ] && [ -d "$NATIVE_ROOT" ]; then
    rm -rf -- "$NATIVE_ROOT"
  fi
}
trap cleanup_compile_inputs EXIT

if [ "$NATIVE_ISOLATION" = 1 ]; then
  NATIVE_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/human-language-book-native.XXXXXX")" || exit 2
fi

if [ "$MATERIALIZE_COMPILE_INPUTS" = 1 ]; then
  # A basename found through TEXINPUTS can follow a symlink even with paranoid
  # reads. This extra search root is outside the per-book sweep below, so guard
  # it here as well. Fail closed on missing/unreadable roots and find errors;
  # the documented local driver must not depend on CI's separate hygiene lint.
  shared_root="$BOOKS/_shared"
  if [ -L "$shared_root" ] || [ ! -d "$shared_root" ]; then
    echo "CANNOT VERIFY: shared TeX root is missing or a symlink: $shared_root" >&2
    exit 2
  fi
  resolved_shared="$(cd "$shared_root" 2>/dev/null && pwd -P)" || {
    echo "CANNOT VERIFY: cannot resolve shared TeX root: $shared_root" >&2
    exit 2
  }
  if [ "$resolved_shared" != "$shared_root" ]; then
    echo "CANNOT VERIFY: shared TeX root resolves outside its expected directory: $shared_root" >&2
    exit 2
  fi
  if ! shared_link="$(/usr/bin/find "$shared_root" -type l -print -quit)"; then
    echo "CANNOT VERIFY: could not inspect shared TeX root: $shared_root" >&2
    exit 2
  fi
  if [ -n "$shared_link" ]; then
    echo "CANNOT VERIFY: shared TeX root contains a symlink: $shared_link" >&2
    exit 2
  fi

  command -v node >/dev/null 2>&1 || {
    echo "CANNOT VERIFY: node is required to derive generated book compile inputs." >&2
    exit 2
  }
  MATERIALIZER="${CHECK_BOOK_COMPILE_MATERIALIZER:-$ROOT/code/packages/typescript/human-language-data/dist/book-cli.js}"
  [ -f "$MATERIALIZER" ] || {
    echo "CANNOT VERIFY: $MATERIALIZER is missing." >&2
    echo "  build @coding-adventures/human-language-data before compiling the books" >&2
    exit 2
  }
  COMPILE_INPUT_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/human-language-book-inputs.XXXXXX")" || {
    echo "CANNOT VERIFY: could not create an isolated book compile-input directory." >&2
    exit 2
  }
  if ! node "$MATERIALIZER" "--materialize-compile-inputs=$COMPILE_INPUT_ROOT"; then
    echo "CANNOT VERIFY: generated book compile-input generation failed." >&2
    exit 2
  fi
  stray_compile_link="$(/usr/bin/find "$COMPILE_INPUT_ROOT" -type l -print -quit 2>/dev/null)"
  if [ -n "$stray_compile_link" ]; then
    echo "CANNOT VERIFY: generated compile-input tree contains a symlink: $stray_compile_link" >&2
    exit 2
  fi
fi

compile_book() {
  local book_dir="$1"
  local track="$2"
  if [ "$NATIVE_ISOLATION" = 1 ]; then
    /usr/bin/python3 "$NATIVE_HELPER" compile --stage "$NATIVE_STAGE" --track "$track" || return 1
    /usr/bin/python3 "$NATIVE_HELPER" export --stage "$NATIVE_STAGE" --track "$track" \
      --destination "$real_dir" --repo "$ROOT"
    return
  fi
  if [ -n "$COMPILE_INPUT_ROOT" ]; then
    local book_input="$COMPILE_INPUT_ROOT/$track/book/book.tex"
    local modality_input="$COMPILE_INPUT_ROOT/$track/book/chapter-modalities.tex"
    if [ ! -f "$book_input" ] || [ -L "$book_input" ]; then
      echo "missing real generated book root: $book_input" >&2
      return 1
    fi
    if [ ! -f "$modality_input" ] || [ -L "$modality_input" ]; then
      echo "missing real compile input: $modality_input" >&2
      return 1
    fi
    # The leading entry is track-specific. Shared preambles request only a
    # basename under paranoid reads, so expose the exact shared TeX directory
    # rather than granting parent traversal or recursively searching the repo.
    # The trailing empty entry preserves kpathsea's standard search path. Any
    # inherited TEXINPUTS remains after the explicit roots rather than being
    # silently discarded.
    local tex_input_dir="$COMPILE_INPUT_ROOT/$track/book"
    local shared_input_dir="$BOOKS/_shared"
    local tex_input_separator=":"
    case "$(uname -s 2>/dev/null)" in
      MINGW*|MSYS*)
        # Native MiKTeX does not understand an MSYS `/tmp/...` path and uses
        # semicolons, not colons, between search roots. Convert only the value
        # passed to TeX; the shell keeps using the POSIX path for its guards.
        tex_input_dir="$(cygpath -w "$tex_input_dir")" || return 1
        shared_input_dir="$(cygpath -w "$shared_input_dir")" || return 1
        tex_input_separator=";"
        ;;
    esac
    ( cd "$book_dir" && \
      TEXINPUTS="$tex_input_dir$tex_input_separator$shared_input_dir$tex_input_separator${TEXINPUTS:-}" \
      latexmk -norc -r "$RC" -xelatex \
        -interaction=nonstopmode -halt-on-error book.tex )
    return
  fi
  ( cd "$book_dir" && latexmk -norc -r "$RC" -xelatex \
      -interaction=nonstopmode -halt-on-error book.tex )
}

# Drive the production compile from the entrypoints the materializer actually
# returned. This makes a missing source-tree `book.tex` the intended state and
# prevents a source directory from entering the publication manifest merely
# because it happens to exist. The static hostile-input test seam keeps its
# legacy source-root discovery when materialization is disabled.
BOOK_DIRS=()
BOOK_DIR_COUNT=0
if [ -n "$COMPILE_INPUT_ROOT" ]; then
  for generated_root in "$COMPILE_INPUT_ROOT"/*/book/book.tex; do
    [ -f "$generated_root" ] || continue
    track="$(basename "$(dirname "$(dirname "$generated_root")")")"
    source_dir="$BOOKS/$track/book"
    if [ ! -d "$source_dir" ]; then
      echo "CANNOT VERIFY: generated book root for $track has no source book directory: $source_dir" >&2
      exit 2
    fi
    BOOK_DIRS+=("$source_dir")
    BOOK_DIR_COUNT=$((BOOK_DIR_COUNT + 1))
  done
  if [ "$BOOK_DIR_COUNT" -eq 0 ]; then
    echo "CANNOT VERIFY: materialization produced no generated book roots." >&2
    exit 2
  fi
else
  for source_root in "$BOOKS"/*/book/book.tex; do
    [ -f "$source_root" ] || continue
    BOOK_DIRS+=("$(dirname "$source_root")")
    BOOK_DIR_COUNT=$((BOOK_DIR_COUNT + 1))
  done
fi

# Bash 3.2 (the macOS system Bash) treats an empty array as unbound under
# `set -u`. The conditional expansion yields zero words when there are no
# source roots, preserving the strict zero-books verdict below.
for dir in "${BOOK_DIRS[@]+"${BOOK_DIRS[@]}"}"; do
  track="$(basename "$(dirname "$dir")")"

  if [ "$WANTED_COUNT" -gt 0 ]; then
    found=0
    for want in "${WANTED[@]}"; do [ "$want" = "$track" ] && found=1; done
    [ "$found" = 1 ] || continue
  fi

  # Figures first: a missing PDF is a compile failure that says nothing about
  # the LaTeX this script exists to test.
  # The whole book directory, resolved. `-L`/`lstat` style checks describe only
  # the FINAL component, so a committed `<track>/book -> /somewhere/else` would
  # be enumerated, written into, and `cd`-ed by latexmk — outside the repo.
  # Resolving once here covers every ancestor at the same time.
  real_dir="$(cd "$dir" 2>/dev/null && pwd -P)" || continue
  case "$real_dir/" in
    "$BOOKS"/*) ;;
    *) printf 'FAIL %-12s book directory resolves outside the tree\n' "$track"
       FAILED=$((FAILED + 1)); continue ;;
  esac

  # NO SYMLINKS ANYWHERE IN THE BOOK DIRECTORY.
  #
  # `check_book_tree_hygiene.py` bans these across the whole tree and CI runs it
  # twice — but CI is not the only caller. This script is documented as the one
  # a human runs locally, and locally nothing runs that lint. So
  #
  #     git checkout <contributor-branch> && ./code/scripts/check-book-compile.sh
  #
  # on Linux or macOS would otherwise still write through a committed
  # `<track>/book/book.aux -> ~/.ssh/authorized_keys`. Not merely a destructive
  # overwrite either: `.aux` content is substantially author-controlled via
  # labels and TOC entries.
  #
  # That is this script's own thesis turned on itself — a control only protects
  # the call sites somebody remembered to invoke it at — so the guarantee lives
  # here too, and does not depend on the caller having run the lint first.
  #
  # A whole-directory sweep rather than a list of filenames: a XeLaTeX run
  # writes at least nine files here (book.aux/.log/.toc/.out/.xdv/.pdf, plus
  # latexmk's own .fdb_latexmk/.fls), and `openout_any=p` follows a link for
  # every one of them because it vets the NAME and then opens it.
  stray_link="$(/usr/bin/find "$dir" -type l -print -quit 2>/dev/null)"
  if [ -n "$stray_link" ]; then
    printf 'FAIL %-12s contains a symlink, which a book build would write through: %s\n' \
      "$track" "$stray_link"
    FAILED=$((FAILED + 1)); continue
  fi

  # The two narrower `[ -L ]` guards (here and on the figure PDFs below) are now
  # redundant with the sweep above. They stay: they are free, they name the
  # specific file rather than the first link found, and a guard that costs
  # nothing is not worth removing from a security path.
  if [ -L "$dir/book.pdf" ]; then
    printf 'FAIL %-12s book.pdf is a symlink\n' "$track"
    FAILED=$((FAILED + 1)); continue
  fi

  if [ "$NATIVE_ISOLATION" = 1 ]; then
    NATIVE_STAGE="$NATIVE_ROOT/$track"
    prepare_args=(prepare --stage "$NATIVE_STAGE" --track "$track" --repo "$ROOT" --books "$BOOKS")
    [ -n "$BOOK_ROOT" ] && prepare_args+=(--fixture)
    [ -n "$COMPILE_INPUT_ROOT" ] && prepare_args+=(--generated "$COMPILE_INPUT_ROOT/$track/book")
    if ! /usr/bin/python3 "$NATIVE_HELPER" "${prepare_args[@]}"; then
      printf 'FAIL %-12s could not stage public native inputs\n' "$track"
      FAILED=$((FAILED + 1)); continue
    fi
    # All subsequent conversion and compilation uses this private copy. The
    # original real_dir survives solely as the bounded artifact export target.
    dir="$NATIVE_STAGE/work/$track/book"
  fi

  # NUL-delimited: a filename containing a newline would otherwise split into
  # two array entries. Not an injection (every expansion below is quoted), but a
  # spurious failure is still a failure nobody can act on.
  svgs=()
  svg_count=0
  # Use the MSYS find explicitly and avoid `sort -z`: Git Bash can resolve
  # `sort` to Windows' `sort.exe`, which consumes `-z` as a filename and leaves
  # this array empty. That would bypass both conversion and the required clean
  # skip, then report a misleading XeLaTeX failure for every illustrated book.
  # Enumeration order does not affect the gate; every SVG is converted first.
  while IFS= read -r -d '' svg; do
    svgs+=("$svg")
    svg_count=$((svg_count + 1))
  done < <(/usr/bin/find "$dir/figures" -name '*.svg' -type f -print0 2>/dev/null)

  if [ "$svg_count" -gt 0 ] && [ -z "$CONVERTER" ]; then
    reason="$(printf '%d figure(s) need an SVG-to-PDF converter; none of rsvg-convert, inkscape or magick is on PATH (install librsvg2-bin)' "$svg_count")"
    if [ "$STRICT" = 1 ]; then
      printf 'FAIL %-12s CANNOT VERIFY: %s\n' "$track" "$reason"
      FAILED=$((FAILED + 1))
    else
      printf 'SKIP %-12s CANNOT VERIFY: %s\n' "$track" "$reason"
      SKIPPED=$((SKIPPED + 1))
    fi
    UNVERIFIED+=("$track: $reason")
    UNVERIFIED_COUNT=$((UNVERIFIED_COUNT + 1))
    continue
  fi

  for svg in "${svgs[@]+"${svgs[@]}"}"; do
    # `find -type f` vetted the INPUT; the derived output path is unchecked, and
    # writing through a committed `figures/foo.pdf` symlink would land outside
    # the tree.
    if [ -L "${svg%.svg}.pdf" ]; then
      printf 'FAIL %-12s %s is a symlink\n' "$track" "$(basename "${svg%.svg}.pdf")"
      FAILED=$((FAILED + 1))
      continue 2
    fi
    figure_log="$(mktemp)" || exit 2
    if ! svg_to_pdf "$svg" "${svg%.svg}.pdf" >"$figure_log" 2>&1; then
      printf 'FAIL %-12s could not convert %s\n' "$track" "$(basename "$svg")"
      tail -n 8 "$figure_log"
      rm -f "$figure_log"
      FAILED=$((FAILED + 1))
      continue 2
    fi
    rm -f "$figure_log"
  done

  log="$(mktemp)"
  # `-norc` and `-no-shell-escape` are not optional here.
  #
  # latexmk reads `latexmkrc` / `.latexmkrc` from its CURRENT DIRECTORY and
  # `eval`s it as Perl. That directory is `<track>/book`, whose contents come
  # from the repository — so without `-norc`, a pull request that adds
  # `<track>/book/latexmkrc` gets arbitrary Perl execution on every machine that
  # runs this gate, before a single line of TeX is parsed.
  #
  # `-r` then loads our own rc from `code/scripts/`, which turns shell escape
  # off — defence in depth for the other direction, `\write18` in a chapter.
  # It is a file rather than an inline `-e '...'` because Git Bash's argv
  # translation splits the quoted Perl and latexmk reads `%O` and `%S` as
  # filenames.
  #
  # DO NOT DROP EITHER FLAG BELIEVING THE OTHER COVERS IT. They are orthogonal,
  # and assuming otherwise is precisely the drift that left the CI job exposed.
  # Measured on latexmk 4.88 against a marker `latexmkrc`:
  #
  #   invocation                                  latexmkrc    shell escape
  #   ------------------------------------------  -----------  -------------------
  #   latexmk -xelatex ...                        EXECUTED     restricted, enabled
  #   latexmk -norc -xelatex ...                  not read     restricted, enabled
  #   shell_escape=f latexmk -xelatex ...         EXECUTED     restricted, enabled
  #   latexmk -norc -r "$RC" -xelatex ...         not read     DISABLED
  #
  # `-norc` stops the rc being READ; it does nothing to shell escape. `-r "$RC"`
  # is what disables shell escape; it does nothing to stop the repo's own rc
  # being read. Neither implies the other. Both, always.
  if compile_book "$dir" "$track" \
      >"$log" 2>&1; then
    printf 'ok   %-12s\n' "$track"
    COMPILED=$((COMPILED + 1))
    # Record the real, containment-checked directory, not the glob's `$dir`, so
    # a consumer resolving these paths lands where this script actually built.
    #
    # A failed append is FATAL. This script runs `set -uo pipefail` without `-e`,
    # so a silent failure here would leave the book out of the manifest while the
    # summary still reported "every selected track was compiled and verified" —
    # a downstream step would then publish fewer books than were built and call
    # it success. That is precisely the vacuous-pass class this script exists to
    # eliminate, so it exits rather than warns.
    if [ -n "$MANIFEST" ]; then
      printf '%s\n' "$real_dir" >> "$MANIFEST" || {
        echo "FATAL: could not append $track to the manifest: $MANIFEST" >&2
        exit 2
      }
    fi
  else
    printf 'FAIL %-12s\n' "$track"
    # The lines that say what actually broke, not the 400 that surround them.
    grep -E "^! |Emergency stop|Fatal error|Missing character" "$log" | head -10
    # In gate mode nobody can re-run this locally to see more, so include the
    # tail as well: the grep above misses failures latexmk reports itself
    # (a missing \input, a font it could not resolve) which never reach book.log
    # in that form.
    [ "$STRICT" = 1 ] && { echo "  --- last 40 lines ---"; tail -n 40 "$log" | sed 's/^/  /'; }
    FAILED=$((FAILED + 1))
  fi
  rm -f "$log"
done

printf '\ncompiled %d, skipped %d, failed %d\n' "$COMPILED" "$SKIPPED" "$FAILED"

# A run that compiled nothing is not a pass. This is the shape that made the
# gate hollow in the first place: "compiled 0, skipped 1, failed 0" and exit 0.
if [ "$STRICT" = 1 ] && [ "$COMPILED" = 0 ]; then
  echo "STRICT: no book was compiled, so this run verified nothing." >&2
  if [ "$UNVERIFIED_COUNT" -gt 0 ]; then
    printf '  %s\n' "${UNVERIFIED[@]}" >&2
  else
    echo "  no track matched the requested selection: ${WANTED[*]:-<all>}" >&2
  fi
  exit 1
fi

if [ "$STRICT" = 1 ]; then
  [ "$FAILED" = 0 ] || exit 1
  echo "STRICT: every selected track was compiled and verified."
  exit 0
fi

# Lenient mode. Say plainly that this is weaker than the gate, so a green local
# run is never read as the gate having passed.
if [ "$UNVERIFIED_COUNT" -gt 0 ]; then
  echo
  echo "NOTE: this was a lenient (non-gate) run and $UNVERIFIED_COUNT track(s) were NOT verified:"
  printf '  %s\n' "${UNVERIFIED[@]}"
  echo "CI runs this script with --strict, where each of those is a failure."
fi
[ "$FAILED" = 0 ] || exit 1
