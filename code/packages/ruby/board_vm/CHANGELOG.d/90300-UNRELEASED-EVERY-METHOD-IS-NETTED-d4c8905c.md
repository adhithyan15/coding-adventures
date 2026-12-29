## Unreleased: every method is netted

- Every method the extension defines, not only the serial ones, turns a Rust
  panic into `RuntimeError("native_panic: ...")` with the panic text escaped
  and cut short, instead of aborting the process (#24263). The net is put on
  where methods are defined (`ext/board_vm_native/src/net.rs`), and
  `test/test_net.rb` makes every one of them panic to show it.
- A panic in work run with the global lock released is carried past Ruby's C
  frames to that net, instead of aborting at the callback.
- The BUILD runs `rake test_and_remove_probes`, which deletes the
  probe-enabled library when the tests end, passing or not.
