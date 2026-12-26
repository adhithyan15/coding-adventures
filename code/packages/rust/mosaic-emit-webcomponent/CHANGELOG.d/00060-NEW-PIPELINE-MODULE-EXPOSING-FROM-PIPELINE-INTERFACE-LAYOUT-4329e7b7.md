- New `pipeline` module exposing `from_pipeline(interface, layout, style)`
  that consumes the three-language pipeline triple (mosmodel +
  moslayout + mosstyle) and emits a Custom Element class with shadow
  DOM, observed attributes per slot, and CustomEvent-based dispatch
  following the UI24 Flux pattern.
