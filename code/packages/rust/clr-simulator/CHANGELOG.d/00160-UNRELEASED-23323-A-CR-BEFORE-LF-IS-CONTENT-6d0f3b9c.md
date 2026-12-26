## Unreleased — #23323 — a CR before LF is content

`input_str` no longer strips the CR of a CRLF ending: `"last\r\n"` reads as
`"last\r"`, as on real CoreCLR, the VM, Wasm, JVM and native. LF is the only
delimiter. This supersedes that part of CLR15 and CLR16. Integer input is
unchanged, since it trims ASCII whitespace.

