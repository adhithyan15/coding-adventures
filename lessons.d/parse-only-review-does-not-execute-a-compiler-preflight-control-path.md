---
category: Rust
---

# Parse-only review does not execute a compiler preflight control path

A reviewed runner parsed successfully but its preflight referenced an undefined observation variable. A textual edit had matched both the ordinary observation assignment and an assignment with a longer variable name. The failure happened before phase creation or compiler dispatch.

Review the exact edit locations and provide a metadata-only mode that exercises the complete real preflight, then exits before phase creation and dispatch. Run that mode before using the recipe. Preserve the failed attempt and distinguish its collector exit from a product test or compiler result. Never overwrite the used runner or invent a completion receipt for the unlaunched phase.
