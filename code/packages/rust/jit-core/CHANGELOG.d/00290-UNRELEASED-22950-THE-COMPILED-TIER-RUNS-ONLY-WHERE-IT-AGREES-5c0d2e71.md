## Unreleased — #22950 — compiled code runs only where it agrees with the interpreter

- Fix: the compiled entry takes its arguments as declared, the interpreter as
  they are. It now runs only when there is one argument of the declared kind
  per parameter; otherwise the interpreter runs it and the report says
  `entry_fallback: EntryArgumentsMismatch`.
- Fix: a function that can run off its end is not compiled (`MayFallOffEnd`);
  the interpreter returns no value there.
- Fix: a `u8_wrap` VM runs nothing compiled (`VmModeNotSupportedByTier`)
  unless the backend answers the new `Backend::honours_u8_wrap`.
- A lifted limit is no longer reported as the reason a function is uncompiled.
