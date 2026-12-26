## Unreleased — #23323 — CLR standard input and output are raw bytes

- **Silent wrong result fixed.** `getchar` read through `Console.Read()`, which decodes UTF-8: the input bytes `C3 A9 FF` reached a Brainfuck echo program as U+00E9 and U+FFFD, unlike every other engine.
- `getchar`, `input_more`, `input_str` and `input_i64` now read one `Console.OpenStandardInput()` stream with `ReadByte`, through `__iir_read_byte`, `__iir_input_more` and `__iir_read_line` (emitted only when used; a module function may not take those names). The launcher no longer sets `Console.InputEncoding`.
- `getchar` still returns `-1` at EOF.
- **Behaviour changes for line input:** `input_str` returns `""` at EOF (it returned null), and a line ends at LF only, so a CR stays in the string, as on the VM, Wasm, JVM and native. (`Console.ReadLine` also ended a line at CRLF or a lone CR.)
- `print_i64` and `write_i64` format with the invariant culture and write through `__iir_write_bytes`. `Console.WriteLine(long)` used the host culture: under `sv_SE` the minus sign came out as the three bytes of U+2212.
