## Unreleased — LANG83 A3 — host byte ops: textual CIL lowering

Synthetic methods over `Console.OpenStandardInput` and the raw stdout writer; bytes are never decoded. The binary artifact path refuses the ops, as it does `trap`. .NET ignores a closed stdout pipe, so that failure is not reported.

