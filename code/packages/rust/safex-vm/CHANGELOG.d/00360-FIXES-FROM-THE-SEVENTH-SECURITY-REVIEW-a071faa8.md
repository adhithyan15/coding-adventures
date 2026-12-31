### Fixes from the seventh security review

- The stops of `text up to` are priced without being copied. Refusing a
  300 MB stop collected every character first (about 2 GiB handed out); it now
  allocates a few hundred bytes. The characters are read one at a time and
  reading stops once the price is over `max_compile_steps`.
- Eight more limits are pinned at their exact edge, where an off-by-one
  survived the tests: the ranges of `nested` content, the nesting depth, the
  capture names, the program bytes, the workspace of `the same text as`
  states, and generation's `max_work`, `max_states` and `max_state_bytes`.
- The measured compile memory is about 750 to 1000 bytes per instruction,
  depending on the pattern, not 752.
- SAFEX21 §12.2 lists what is still copied or built before its own budget is
  looked at.
