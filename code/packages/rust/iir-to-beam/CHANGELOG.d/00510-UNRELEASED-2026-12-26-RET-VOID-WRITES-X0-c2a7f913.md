## Fixed: `ret_void` returned an unwritten `{x,0}`

A function with no value emitted a bare `return`. Its caller copied whatever
term was left in `{x,0}` into a register and declared it a GC root. It now
returns `[]`. Found by `beam-strict-machine` (#23610); `erlc +from_asm` rejects
the old shape as `uninitialized_reg`.
