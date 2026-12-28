- KILN22 pilot gate: a package may declare one input that is neither its own
  nor the judge's, its contract `code/specs/contracts/<pkg>/<pkg>.warrant`
  (exact path, input only, not of a `dep:` action). The gate reads base's and
  head's copies and refuses a change whose declared tests do not stand for every
  block of both (`contract-untested`, `contract-unreadable`; fixed text;
  CWE-22, CWE-59, CWE-693). Before this, the declaration was
  `input-outside-judge`. The pilot workflow now checks out `pbt` and `fuzz`.
  A marker may list `retired_tests`: declared test names accepted without a
  block, read from the tree under test by the gate and by `pilot run`. A block
  is removed in two changes, contract and entry first, test and entry second,
  never in one. An entry with no test left is reported as `INFO stale-entry`.
