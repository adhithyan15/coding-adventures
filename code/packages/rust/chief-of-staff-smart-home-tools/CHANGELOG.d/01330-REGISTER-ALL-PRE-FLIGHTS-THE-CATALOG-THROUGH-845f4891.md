- `register_all` pre-flights the catalog through
  `InMemoryToolRuntime::check_registration` before registering any of it.
  It would otherwise return on the first refusal with everything ahead of it
  already wired, leaving a runtime whose contents depend on catalog order --
  on an agent surface that is the fifteen peer-naming tools, but a duplicate
  id or an invalid definition strands it the same way.
