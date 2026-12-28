## Unreleased — 2026-12-26 — LANG108: preparation lowers rich I/O onto the core prelude

Every compile path runs `lower_core_io` first (new `AotError::CoreIo`), so a Twig or hand-built module with a rich I/O form compiles to the host byte ops. The `print_str` to `print_string` rewrite is deleted. Twig's own `print` still becomes the `io_out` port op.

