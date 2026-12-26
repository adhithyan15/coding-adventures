## [0.1.0] - 2026-12-26

### Changed

- Built on the effect-machine and host-ports APIs that report lapsed effects.
  New public `Lapse` and `Input::Lapsed`. A lapsed, lost, abandoned or
  cancelled effect is never asked for again: a running job ends `InDoubt` and
  latched.
- A giving-up driver now leaves the job `InDoubt` even before its first byte.

### Fixed

- A die-cut label, or a piece of another outline, could be printed on when the
  request named a roll of the same width.
- A result of the wrong kind for the call in progress could stall a job; it is
  now a failed call.

### Added

- Properties PS-P1 to PS-P22, each falsified by a `cfg(test)` defect; hostile,
  misbehaving-part and second-implementation tests; 10,000 fuzzed cases per
  status model.

### Not built (PRN05, "Divergence")

- Waiting out a `Hold`, inferred completion, busy polling and streamed pages.
  Each fails closed.

### Fixed after review

- Connect bytes could be written during a job, while latched or while the
  printer might be printing.
- A refused `Start` stalled a self-driven job with no ending.
- A job swapped mid-run had its pages printed and reported under the first.
- "Printing" heard for one page let a repeated "done" confirm the next; heard
  before the first byte it was ignored.
- `assume_in_doubt` and `Session::new_in_doubt` carry a latch over a restart.
- A restored session that was told the printer might be printing could send a
  job without ever sending the connect bytes.
