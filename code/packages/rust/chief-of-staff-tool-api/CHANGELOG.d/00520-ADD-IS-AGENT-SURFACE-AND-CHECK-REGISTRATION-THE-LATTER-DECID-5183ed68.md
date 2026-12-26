- Add `is_agent_surface()` and `check_registration()`. The latter decides
  without mutating whether a definition would register, so a bulk registrar
  can pre-flight its whole catalog and refuse as a unit. `register_handler`
  calls it rather than repeating the checks, so the two cannot drift -- a
  pre-flight testing a SUBSET would report "this catalog will register" and
  then half-wire the runtime anyway, which is the failure it exists to
  prevent with a check in front of it saying otherwise.
