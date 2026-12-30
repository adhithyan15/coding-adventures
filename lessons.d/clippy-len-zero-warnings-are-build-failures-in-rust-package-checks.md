# Clippy `len-zero` warnings are build failures in Rust package checks

Repository Rust package checks run Clippy with `-D warnings`. Use `is_empty()`
for an emptiness check instead of comparing `len()` to zero; otherwise an
otherwise passing test build fails at the lint stage.
