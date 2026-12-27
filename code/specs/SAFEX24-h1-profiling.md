# SafeX H1 profiling diagnostics

## Purpose

Keep focused performance investigations reproducible without introducing a
fixed ratio stopping target. A diagnostic is separate from publication-length
H1 results. Identify concrete slow paths and preserve resource accounting.

## Driver

An application example in `safex-bench` reads an explicitly named candidate
file and supplies a monotonic clock to the existing library interfaces. It
writes JSON or accounting records to standard output; no downloads, corpus
execution or automatic repository mutations are performed. Existing declared
candidate-read and clock capabilities cover this application boundary. The
reusable benchmark and VM libraries gain no host authority.

Modes:

- `workloads`: existing H1 workloads with eleven samples / 30 ms floor.
- `corpus FILE`: unchanged H1 selection/judging, 200 measured patterns,
  1 MiB texts, five samples / 2 ms floor.
- `full-corpus FILE`: the same selection with thirty samples / 100 ms floor.
- `profile FILE`: isolate core VM, regex adapter and prefiltered PikeVM
  `find_all` for the 49 judged rows of the fixed historical PyPI corpus.
- `focused FILE`: seventeen samples / 20 ms floor for six explicitly recorded
  corpus indices selected from slow cases. This set is not representative.
- `accounting`: deterministic ordinary small patterns/texts under varied
  step/decode limits, both capture modes, boundaries and equality states.

Corpus modes require the historical PyPI candidate count of 63,343. Count
checks detect incomplete inputs; verify artifact/member hashes separately to
establish corpus identity. Focused selection and expected row counts are
explicit diagnostics, never production matching behavior. Raw patterns remain
outside git. Record exact artifact/member hashes, source blobs, build settings,
immutable binary hashes, sampling and run order alongside timing evidence.

## Measurement discipline

Compare matching results and resource use independently from time. Pin paired
runs to one CPU, keep builds/checkouts out of the measurement interval, repeat
in both orders for focused experiments, and retain unchanged/slower cases.
Do not mistake synthetic accounting cases for corpus timing or a short timing
sample for a publication-length measurement. This driver invokes only H1;
PCRE2 is not an H1 search engine.

## Capture retention isolation

A `focused-discard FILE` diagnostic may use the existing regex front end's
explicit `CaptureMode::Discard` option while leaving the historical H1
configuration unchanged. Report the selected capture mode beside timings.
Compare spans before timing: this mode changes the requested output contract,
so reduced capture work is not an optimization of the capture-preserving API
and must not be folded into its benchmark figures. Keep zero-group cases as
controls. Use this to decide whether capture storage deserves further work.

## Descriptive reports without a fixed target

The owner's current instruction removes specific performance targets. New H1
reports use schema 3: retain every ratio, raw engine measurement, workload and
corpus pool, row classification and confidence interval, but omit `bar` and
`within_bar`. These reports describe costs and remaining inefficiencies without
a ratio pass/fail verdict. Row classification remains a diagnostic grouping;
scan and idle cases remain visible. Existing schema 1/2 data and its renderer
remain compatible and retain their historical verdicts. Historical results are
not rewritten. Tests check unchanged medians and both report forms.
