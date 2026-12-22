# The trace guards close the round-3 review gaps

Follow-up to #22392, closing #22407. Test files and KILN04 only; production code is unchanged.

- **The ambient guard** (`internal/trace/injected_switches_test.go`) now
  flags these, each a committed negative control:
  - the bare descriptor directories `/proc/self/fd`, `/proc/self/fdinfo` and `/dev/fd`. The round-3 change had required a trailing slash;
  - `/proc/thread-self`;
  - `os.Getpid`, which would build `/proc/<pid>/` at run time.
- **The switch guard** (`trace_switch_guard_test.go`) now follows an element or map key whose type is left out. It goes through pointers and nested slices, arrays and maps of `trace.Options`. This covers `[]*trace.Options{{...}}`, `[][]trace.Options{{{...}}}` and map keys and values, each a negative control.
- KILN04 lists what is still out of reach:
  - a path built at run time;
  - a named slice or map type of `trace.Options`.
