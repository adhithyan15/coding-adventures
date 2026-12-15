/*
 * daw_studio_ffi.h
 *
 * DAW07 — Confined C-ABI FFI boundary for daw-studio-engine.
 *
 * Guarantees:
 * - Opaque DawStudioHandle ownership (create -> load/save/render/bounce -> destroy).
 * - Idempotent double-destroy safety via NULL-writing out-pointer.
 * - Pre-flight NULL, alignment, wraparound, overlap, and bound checks.
 * - Thread-local diagnostic error retrieval via daw_studio_last_error.
 * - Volatile zero-on-free byte buffer reclamation via daw_studio_free_bytes.
 */

#ifndef DAW_STUDIO_FFI_H
#define DAW_STUDIO_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Opaque multi-track DAW studio session handle owned by daw-studio-ffi. */
typedef struct DawStudioHandle DawStudioHandle;

/** Operation succeeded. */
#define DAW_STATUS_OK 0
/** A required pointer argument was NULL (CWE-476). */
#define DAW_STATUS_NULL_POINTER 1
/** An argument failed alignment, aliasing, wraparound, range, or NUL checks (CWE-20). */
#define DAW_STATUS_INVALID_ARGUMENT 2
/** A frame count, byte length, or resource budget exceeded hard bounds (CWE-400). */
#define DAW_STATUS_LIMIT_EXCEEDED 3
/** Output stereo buffers (or handle storage) overlap in memory (CWE-787 / CWE-125). */
#define DAW_STATUS_OVERLAPPING_BUFFERS 4
/** Input JSON bytes were not valid UTF-8 (CWE-20). */
#define DAW_STATUS_INVALID_UTF8 5
/** Underlying daw-studio-engine rejected the project, DSP chain, or WAV bounce. */
#define DAW_STATUS_ENGINE_ERROR 6
/** An unexpected Rust panic was caught at the ABI boundary. */
#define DAW_STATUS_PANIC 7

/**
 * Create a new empty DawStudioHandle session.
 *
 * @param sample_rate_hz Session sample rate in Hz ([8000.0, 384000.0]).
 * @param tempo_bpm Initial tempo in BPM.
 * @param ppqn Pulses per quarter note.
 * @param out_handle Receives newly allocated opaque handle on success (NULL on failure).
 * @return DAW_STATUS_OK on success, or a non-zero DAW_STATUS_* code.
 */
int32_t daw_studio_create(
    double sample_rate_hz,
    double tempo_bpm,
    uint16_t ppqn,
    DawStudioHandle **out_handle
);

/**
 * Destroy a DawStudioHandle and write NULL back to *handle_ptr.
 *
 * If handle_ptr is non-NULL, aligned, and *handle_ptr is already NULL,
 * returns DAW_STATUS_OK as an idempotent double-destroy no-op (CWE-415 / CWE-416).
 *
 * @param handle_ptr Address of the caller's handle variable.
 * @return DAW_STATUS_OK on success, or a non-zero DAW_STATUS_* code.
 */
int32_t daw_studio_destroy(DawStudioHandle **handle_ptr);

/**
 * Transactionally parse and load a UTF-8 StudioProject JSON payload into handle.
 * If validation fails, handle's prior session state remains untouched.
 *
 * @param handle Valid mutable studio handle.
 * @param json_ptr Pointer to UTF-8 JSON bytes (no interior NUL bytes).
 * @param json_len Byte length of JSON payload ([2, 4194304]).
 * @return DAW_STATUS_OK on success, or a non-zero DAW_STATUS_* code.
 */
int32_t daw_studio_load_json(
    DawStudioHandle *handle,
    const uint8_t *json_ptr,
    size_t json_len
);

/**
 * Serialize the active project in handle to canonical compact UTF-8 JSON bytes.
 * Caller owns the returned buffer and must release it with daw_studio_free_bytes.
 *
 * @param handle Valid studio handle.
 * @param out_ptr Receives heap-allocated UTF-8 JSON byte buffer.
 * @param out_len Receives byte length of the output buffer.
 * @return DAW_STATUS_OK on success, or a non-zero DAW_STATUS_* code.
 */
int32_t daw_studio_save_json(
    const DawStudioHandle *handle,
    uint8_t **out_ptr,
    size_t *out_len
);

/**
 * Render `frames` stereo f64 samples into disjoint caller-owned buffers.
 *
 * @param handle Valid mutable studio handle.
 * @param left_ptr Writable f64 buffer of at least `frames` elements.
 * @param right_ptr Writable f64 buffer of at least `frames` elements, disjoint from left_ptr.
 * @param frames Number of stereo frames to render ([1, 65536]).
 * @return DAW_STATUS_OK on success, or a non-zero DAW_STATUS_* code.
 */
int32_t daw_studio_render_stereo(
    DawStudioHandle *handle,
    double *left_ptr,
    double *right_ptr,
    size_t frames
);

/**
 * Deterministically reset playback and bounce `duration_seconds` of stereo 16-bit RIFF/WAVE.
 * Caller owns the returned buffer and must release it with daw_studio_free_bytes.
 *
 * @param handle Valid mutable studio handle.
 * @param duration_seconds Bounce duration in seconds ((0.0, 600.0]).
 * @param out_ptr Receives heap-allocated RIFF/WAVE byte buffer.
 * @param out_len Receives byte length of the output buffer.
 * @return DAW_STATUS_OK on success, or a non-zero DAW_STATUS_* code.
 */
int32_t daw_studio_bounce_wav(
    DawStudioHandle *handle,
    double duration_seconds,
    uint8_t **out_ptr,
    size_t *out_len
);

/**
 * Copy the calling thread's last FFI error message (UTF-8 + NUL terminator) into buf_ptr.
 *
 * @param buf_ptr Writable destination buffer of capacity buf_cap bytes.
 * @param buf_cap Capacity of buf_ptr in bytes.
 * @return Full byte length of the last error (excluding NUL), or 0 if empty / invalid ptr / buf_cap == 0.
 */
size_t daw_studio_last_error(char *buf_ptr, size_t buf_cap);

/**
 * Volatile-zero and free a byte buffer returned by daw_studio_save_json or daw_studio_bounce_wav.
 * Passing NULL or len == 0 is a safe no-op.
 *
 * @param ptr Pointer previously returned via out_ptr.
 * @param len Exact byte length previously returned via out_len.
 */
void daw_studio_free_bytes(uint8_t *ptr, size_t len);

#ifdef __cplusplus
}
#endif

#endif /* DAW_STUDIO_FFI_H */
