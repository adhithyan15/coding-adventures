### Added: `NetlistBuilder::module` (ING05 B9, #21584)

`module(name)` returns the body of a defined module, so a block that reuses a module by name can
check that it is the circuit it expects (`hnl-bricks-io`'s `reset_sync_module` does).

