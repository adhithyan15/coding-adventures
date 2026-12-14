# A test controller must observe the selected interpreter

An installed-profile controller can accept a mislabeled runtime when its
version, ABI, and platform fields come from a fixture or caller label while
the executable comes from a separate path. A passing artifact test then
describes neither the selected executable nor a verified runtime.

Before constructing an installed command plan, resolve the selected
executable, record its mode and digest, and query that same path with a fixed
bounded subprocess invocation. Derive the reported runtime fields from that
query, compare them with the profile's declared pin, and recheck the executable
identity around each command. Retain a negative test that selects a real
different interpreter and proves the controller rejects the mismatched pin.

This binds the report to the selected file bytes and observed process output.
It does not independently establish who built that executable or attest its
runtime claims; those limits belong in the qualification record.
