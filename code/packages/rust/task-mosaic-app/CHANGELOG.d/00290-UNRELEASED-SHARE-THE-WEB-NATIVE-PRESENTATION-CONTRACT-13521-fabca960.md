## [Unreleased] — share the web/native presentation contract (#13521)

The native adapter now consumes the same data-driven lifecycle fixture as the
real web/WASM controller. Each checkpoint compares canonical engine state and
user-visible core slots across navigation, task scheduling and lifecycle,
project/complexity changes, and snapshot restoration; deliberate host-only
theme and locale behavior is documented rather than silently normalized.

