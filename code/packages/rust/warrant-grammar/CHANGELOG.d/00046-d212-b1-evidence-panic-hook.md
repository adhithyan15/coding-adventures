# Isolate B1 evidence from the platform default panic hook

The accepted B1 tuple evidence run now installs the same no-op panic hook used
by the generated `run_main` path while it measures the recoverable panic
example. The inherited platform hook formats and prints panic diagnostics
inside the allocator observation window, contributing 10,448 bytes on Windows
against the existing 128-byte bound. The fixture bound and accepted evidence
remain unchanged. The separate native-call allocating-hook control still
proves that a real 256-byte hook allocation is measured and rejected.
