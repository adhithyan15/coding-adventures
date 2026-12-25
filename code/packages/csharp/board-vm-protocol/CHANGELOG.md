# Changelog

## 0.1.0

- Add bounded C# Board VM v1 frame, primitive, and BVM09 Slice 1 payload codecs.
- Add live shared-corpus tests, public codec branch witnesses, and the TAP coverage adapter.
- Pin this package to .NET SDK 10 and gate its CI setup from the validated per-platform build plan.
- Enforce payload budgets before string scans and owned-array copies; include the TAP child-process failure witness in the coverage target.
