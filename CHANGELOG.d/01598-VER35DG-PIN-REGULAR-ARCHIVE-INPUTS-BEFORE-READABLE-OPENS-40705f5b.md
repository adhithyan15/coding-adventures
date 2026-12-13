### VER35DG — Pin regular archive inputs before readable opens

Replace the release archive opener with the existing Linux/procfs held-inode adapter so special-file refusal occurs before a readable leaf open. Borrow the descriptor explicitly, retain final pin and parser stamp checks, and preserve consumer exceptions and every parser/capture/hash/gate/regex behavior. Add guarded device/proc/identity/lease/closure controls and document actual platform/trust qualification. No publication/F13 authority changes. Refs #21371/#21356/#21161/#21158.

Preserve the isolated trusted-main application topology: load only resolved
trusted siblings and extract gate plus reader from one main commit at all
three workflow sites. Four real copied-entry/staging test groups cover hostile
CWD/PYTHONPATH shadows, missing trusted dependencies and mutation refusals.
No publish triggers, credentials, approval or F13 semantics change.
