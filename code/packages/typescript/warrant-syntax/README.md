# Warrant syntax for TypeScript

This package starts the TypeScript Warrant front end with source admission and
byte-coordinate mapping. It follows [VER04a](../../../specs/VER04a-warrant-source-admission.md).
The generated scanner will read the normalized byte view from an admitted
document. Layout capture and parsing are the next front-end slices.

```typescript
import { SourceDocument } from "@coding-adventures/warrant-syntax";

const document = SourceDocument.admit(new TextEncoder().encode("name\r\n"));
const newline = document.originalSpan(4, 5);
// The one normalized LF maps to original bytes [4, 6).
```

Pass a non-shared `Uint8Array` view. Admission preserves an owned, immutable
snapshot and folds CRLF to LF. The original and normalized byte arrays remain
private. `originalByteAt` and `normalizedByteAt` return individual bytes.
`originalSpan` accepts half-open normalized byte ranges on UTF-8 boundaries
and returns byte offsets, one-based line numbers, and one-based byte columns.
`normalizedText([start, end])` decodes the same range as a string.

`SourceDocument.admit` throws `SourceAdmissionError` with code `W0001`, a closed
refusal kind, and an original byte range where applicable. You can lower the
source size, buffer, and scan work limits through `SourceLimits`. The buffer
charge includes the input snapshot and line index. CRLF requires an additional
normalized buffer.

The package has no runtime dependencies. `BUILD` compiles its public JavaScript
and type declarations and then tests the compiled entry. The shared
[Warrant layout corpus](../../../specs/fixtures/warrant-layout-v1/README.md)
verifies source admission and the original coordinates of recorded boundaries.
