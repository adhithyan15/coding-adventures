# Include panic normalization in the B1 raw heap budget

Raise the `raw` heap bound in the D005b1 tuple fixture from 128 to 192 bytes.
The observer measures through panic capture and conversion into `Err(PANIC)`;
macOS ARM64 CI measured 144 bytes on that path. The revised bound keeps 48
bytes of headroom while retaining the heap observer, normalized-panic result
assertion, and existing heap-bound negative controls.
