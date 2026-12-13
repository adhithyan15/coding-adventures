---
category: Testing & coverage
---

# A wrapper call is not a local intrinsic statement witness

The first bundled statement suite required a local copy intrinsic from a stable
`core::ptr::copy_nonoverlapping` call. Actual optimized local MIR retained only
the external SDK wrapper call. The control correctly refused after ten frames;
zero local intrinsic statements could not substitute for the requested witness
or prove that the SDK performs no memory operation.

Preserve the failed frames and the stable wrapper as an explicit opaque-SDK
gap witness. Add a separate direct `core::intrinsics` fixture with narrowly
scoped bootstrap/feature context and require the actual local intrinsic tag.
Keep that feature context out of normal/consumer builds, record it explicitly,
and do not relax the original witness or infer absence of effects from a
wrapper whose body has not been projected.
