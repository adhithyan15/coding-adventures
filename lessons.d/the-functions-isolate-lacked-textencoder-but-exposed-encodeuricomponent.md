---
category: TypeScript / JavaScript
---

# The functions isolate lacked TextEncoder but exposed encodeURIComponent

The capture plan for two pending source blobs used `TextEncoder` to count UTF-8 bytes before building a bounded bridge command. A `typeof` probe in the actual `functions.exec` isolate returned `undefined` for `TextEncoder` and `function` for `encodeURIComponent`. An earlier 426-byte connector read predates this probe. The probe happened before either planned request, so it caught a runtime assumption before the two pending one-shot reads.

JavaScript globals are host-specific. Availability in Node or a browser does not establish availability in the `functions.exec` isolate. Probe required globals in the exact host before any one-shot external read.

`String.length` counts UTF-16 code units, not UTF-8 bytes: `é` has length 1 and encodes to 2 UTF-8 bytes; `😀` has length 2 and encodes to 4. A byte-limited transport must bound encoded bytes. `encodeURIComponent` being present does not by itself validate an alternate byte-count or transport path. If the host has no verified byte-count path, stop before the request. Test non-ASCII data, serialization roundtrip, and exact byte-cap boundaries in that same host before using an alternate path.
