# daw-studio-ffi

Confined C-ABI FFI boundary (`DAW07`) for [`daw-studio-engine`](../daw-studio-engine/README.md), providing an opaque handle lifecycle (`DawStudioHandle`), declared `ffi:call:daw_studio_ffi` with `unsafe_code`/`foreign_linkage` exceptions in [`required_capabilities.json`](required_capabilities.json), and Family-1 memory safety guarantees.

## Security Guarantees

- **Strict `unsafe` Confinement**: `#![deny(unsafe_op_in_unsafe_fn)]`; all `unsafe` blocks are confined strictly to the 8 `extern "C"` boundary functions in [`src/lib.rs`](src/lib.rs).
- **ABI Unwind Safety**: Every `extern "C"` entry point wraps its entire body in `std::panic::catch_unwind(AssertUnwindSafe(...))`.
- **CWE-476 (NULL Pointer Dereference)**: Rejects NULL pointers across all entry points; `daw_studio_free_bytes(NULL, ...)` and `daw_studio_destroy` on an already-NULL `*handle_ptr` are safe no-ops.
- **CWE-125 / CWE-787 (Out-of-Bounds & Buffer Overlap)**: Enforces `MAX_PROJECT_BYTES` (`4 MiB`), `MAX_BLOCK_FRAMES` (`65_536`), `MAX_FFI_ALLOC_BYTES` (`64 MiB`), `checked_add` address-wraparound checks, alignment checks, out-pointer aliasing rejection, interior NUL & UTF-8 validation, and `usize` byte-interval disjointness checks (`[left, left + frames * 8)` vs `[right, right + frames * 8)`) before creating `&mut [f64]` slices.
- **CWE-415 / CWE-416 (Double Free / Use-After-Free)**: `daw_studio_destroy(DawStudioHandle **handle_ptr)` writes `NULL` back to `*handle_ptr` before reclaiming `Box<DawStudioHandle>`. `daw_studio_free_bytes` volatile-zeroes every byte with a `SeqCst` compiler fence before freeing `Box<[u8]>`.
- **Formal Warrant**: [`daw-studio-ffi.warrant`](daw-studio-ffi.warrant) (mirrored byte-identically from `code/specs/daw-studio-ffi.warrant`).

## C ABI Surface (`include/daw_studio_ffi.h`)

```c
int32_t daw_studio_create(double sample_rate_hz, double tempo_bpm, uint16_t ppqn, DawStudioHandle **out_handle);
int32_t daw_studio_destroy(DawStudioHandle **handle_ptr);
int32_t daw_studio_load_json(DawStudioHandle *handle, const uint8_t *json_ptr, size_t json_len);
int32_t daw_studio_save_json(const DawStudioHandle *handle, uint8_t **out_ptr, size_t *out_len);
int32_t daw_studio_render_stereo(DawStudioHandle *handle, double *left_ptr, double *right_ptr, size_t frames);
int32_t daw_studio_bounce_wav(DawStudioHandle *handle, double duration_seconds, uint8_t **out_ptr, size_t *out_len);
size_t  daw_studio_last_error(char *buf_ptr, size_t buf_cap);
void    daw_studio_free_bytes(uint8_t *ptr, size_t len);
```

## Verification

```bash
cargo clippy --locked -p daw-studio-ffi --all-targets -- -D warnings
cargo test --locked -p daw-studio-ffi
```
