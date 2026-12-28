### Added - injectable reference backend selection

Added immutable execution-selection information, a narrow injectable
`BackendSelector`, and independent checks of proposals against implemented
support and requested requirements. Auto and explicit Reference use the
existing interpreter; BulkRequired and NativeRequired return typed errors.
No selector is retained or called while matching, and refused configuration
leaves the previous selection intact.

Fault-provider tests cover every mode/proposal combination, declined proposals,
unavailable executors, requirement mismatches and callback counts. Unicode
capture results and logical usage/resource failures are compared across modes,
including private probes that observe usage after failure. This first SAFEX26
slice adds no accelerated executor, native compiler, hardware inspection,
program identity token, runtime dependency or host capability.
