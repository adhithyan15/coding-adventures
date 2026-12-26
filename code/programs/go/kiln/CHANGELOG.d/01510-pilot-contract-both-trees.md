- KILN22 pilot gate: a package may declare one input that is neither its own
  nor the judge's, its contract `code/specs/contracts/<pkg>/<pkg>.warrant`
  (exact path, input only, not of a `dep:` action). The gate reads base's and
  head's copies and refuses a change whose declared tests do not stand for every
  block of both (`contract-untested`, `contract-unreadable`; fixed text;
  CWE-22, CWE-59, CWE-693). Before this, the declaration was
  `input-outside-judge`. The pilot workflow now checks out `pbt` and `fuzz`.
