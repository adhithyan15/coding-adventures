- Add `CompositeModelToolDispatcher`, several `ModelToolDispatcher`s behind one,
  routed by tool name. The service composed exactly one dispatcher, which is
  what made smart home *the* model tool surface rather than one agent among
  several: there was no way to add a second source without replacing the first.
