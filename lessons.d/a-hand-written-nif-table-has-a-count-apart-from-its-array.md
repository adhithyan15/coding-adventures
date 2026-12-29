---
category: Native extensions & FFI
---

# A hand-written NIF table has a count apart from its array, and a stale count unloads the last function silently

Adding `sim_link_time` to `board_vm_native` grew the `[ErlNifFunc; N]` array to 21 but left `num_of_funcs: 20` in the entry. It compiled; the BEAM simply never loaded the last function, so an unrelated test failed with `:not_loaded`. Derive both from one constant, and run the whole test suite after adding a NIF, not only the new test.
