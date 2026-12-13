### VER35DG — Pin regular archive inputs before readable opens

Replace the release archive opener with the existing Linux/procfs held-inode adapter so special-file refusal occurs before a readable leaf open. Borrow the descriptor explicitly, retain final pin and parser stamp checks, and preserve consumer exceptions and every parser/capture/hash/gate/regex behavior. Add guarded device/proc/identity/lease/closure controls and document actual platform/trust qualification. No publication/F13 authority changes. Refs #21371/#21356/#21161/#21158.
