---
category: Testing & coverage
---

# Retain failed compiler frames locally while keeping public refusals fixed

The first fixed native-link fixture failed with a deliberately generic public
refusal, which did not reveal the missing prerequisite. A local diagnostic
observer saved the raw compiler frame and then called the unchanged verifier.
It showed Rust requesting its unstaged self-contained linker. Specify the
selected GNU BFD driver and fixed flags explicitly before implementing that
profile; retain failure evidence locally without printing raw paths/payloads
in public refusal records or turning an unrelated failure into a good control.

The diagnostic observer must preserve the verifier call and outcome. It is
logging, never a patched pass condition or an unconfined replacement build.
When editing a spec for the correction, use the actual complete source line
as patch context; a split prose-line assumption also caused a rejected no-op
patch during this change.
