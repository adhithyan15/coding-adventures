---
category: Security boundaries
---

# Validate the native typed array element brand before accessing typed array slots

Independent review of the snapshot receiver found a medium input-boundary bug:
ArrayBuffer.isView plus a Uint8Array prototype comparison did not establish
native element kind. A caller-owned non-byte view can adopt that prototype;
the subsequent copy may convert elements or throw a native TypeError outside
the documented fixed refusal. DataView can fail even earlier at slot getters.
No unfixed reproduction was executed and the head was not approved or pushed.

Require the captured native TypedArray Symbol.toStringTag getter to report
exactly Uint8Array before any length/buffer getter or copy. Unlike looking up
a caller tag, that getter checks internal element kind under the stated intact
VM-intrinsics assumption. Retain the separate ordinary-buffer brand check.
After applying the fix, test owned Number/BigInt/DataView objects with changed
prototypes and a genuine byte view with a throwing own tag getter. Refuse
unsupported brands with the fixed error; do not reinterpret their elements.
