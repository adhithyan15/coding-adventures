## Unreleased — LANG83 A3 — host byte ops: JVM lowering

Synthetic static methods over `System.in` / `System.out`, with no host class. A write failure reports `host: WriteFailed` and exits 1. An `IOException` from `read` is not caught (no exception tables).

