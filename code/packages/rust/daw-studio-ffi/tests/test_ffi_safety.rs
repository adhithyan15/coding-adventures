//! Hostile C-ABI memory-safety and lifecycle integration tests for `daw-studio-ffi`.
//!
//! Covers:
//! - CWE-476: NULL pointer handling across all 8 FFI entry points + `free_bytes(NULL, ...)`.
//! - CWE-20: Alignment, out-pointer aliasing, wraparound, invalid UTF-8, interior NUL.
//! - CWE-400 / CWE-190: Frame count (`0`, `65537`, `usize::MAX`) and JSON size (`0`, `1`, `MAX+1`) bounds.
//! - CWE-787 / CWE-125: Exact, partial, and adjacent-disjoint stereo buffer overlap checks.
//! - CWE-415 / CWE-416: Idempotent double-destroy via NULL-writing out-pointer.
//! - Thread-local `daw_studio_last_error` recording, bounded truncation, and OK clearing.
//! - Full create -> load JSON -> save JSON -> render stereo -> bounce WAV -> decode WAV -> destroy roundtrip.

use std::ffi::{c_char, CStr};
use std::ptr;

use coding_adventures_test_bootstrap::prng::SplitMix64;
use daw_studio_engine::{
    to_json, InstrumentKind, StudioClip, StudioNote, StudioProject, TrackFxConfig, TrackSpec,
    MAX_BLOCK_FRAMES, MAX_PROJECT_BYTES, SUBNORMAL_THRESHOLD,
};
use daw_studio_ffi::{
    daw_studio_bounce_wav, daw_studio_create, daw_studio_destroy, daw_studio_free_bytes,
    daw_studio_last_error, daw_studio_load_json, daw_studio_render_stereo, daw_studio_save_json,
    DawStudioHandle, DAW_STATUS_ENGINE_ERROR, DAW_STATUS_INVALID_ARGUMENT,
    DAW_STATUS_INVALID_UTF8, DAW_STATUS_LIMIT_EXCEEDED, DAW_STATUS_NULL_POINTER, DAW_STATUS_OK,
    DAW_STATUS_OVERLAPPING_BUFFERS, MAX_FFI_ALLOC_BYTES,
};
use pcm_audio::from_wav_bytes;

fn read_last_error_string() -> (usize, String) {
    let mut buf = [0 as c_char; 512];
    // SAFETY: `buf` is valid writable storage of 512 bytes.
    let full_len = unsafe { daw_studio_last_error(buf.as_mut_ptr(), buf.len()) };
    // SAFETY: `daw_studio_last_error` always writes a trailing NUL when `buf_cap > 0`.
    let text = unsafe { CStr::from_ptr(buf.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    (full_len, text)
}

fn sample_project_json() -> String {
    let mut proj =
        StudioProject::new("ffi-roundtrip", "FFI Roundtrip", 48_000.0, 120.0, 480).unwrap();
    proj.tracks.push(TrackSpec {
        id: "synth-1".to_string(),
        name: "Lead Synth".to_string(),
        instrument: InstrumentKind::Subtractive,
        midi_channel: 0,
        gain_db: 0.0,
        pan: -0.25,
        mute: false,
        solo: false,
        fx: TrackFxConfig::default(),
        clips: vec![StudioClip {
            id: "clip-1".to_string(),
            start_tick: 0,
            duration_ticks: 960,
            notes: vec![
                StudioNote {
                    start_tick: 0,
                    duration_ticks: 480,
                    note: 60,
                    velocity: 108,
                    pitch_bend_cents: 0.0,
                },
                StudioNote {
                    start_tick: 480,
                    duration_ticks: 480,
                    note: 67,
                    velocity: 100,
                    pitch_bend_cents: 0.0,
                },
            ],
            bols: None,
        }],
    });
    proj.tracks.push(TrackSpec {
        id: "tabla-1".to_string(),
        name: "Tabla Groove".to_string(),
        instrument: InstrumentKind::Tabla,
        midi_channel: 9,
        gain_db: -2.0,
        pan: 0.25,
        mute: false,
        solo: false,
        fx: TrackFxConfig::default(),
        clips: vec![StudioClip {
            id: "clip-2".to_string(),
            start_tick: 0,
            duration_ticks: 960,
            notes: vec![],
            bols: Some("Dha Dhin Dhin Dha".to_string()),
        }],
    });
    to_json(&proj).expect("serialize sample project")
}

#[test]
fn hostile_null_pointers_rejected_for_every_entry_point() {
    let mut handle: *mut DawStudioHandle = ptr::null_mut();
    let json = b"{}";
    let mut out_ptr: *mut u8 = ptr::null_mut();
    let mut out_len: usize = 0;
    let mut left = [0.0_f64; 16];
    let mut right = [0.0_f64; 16];

    unsafe {
        // create: NULL out_handle
        assert_eq!(
            daw_studio_create(48_000.0, 120.0, 480, ptr::null_mut()),
            DAW_STATUS_NULL_POINTER
        );
        assert!(read_last_error_string().0 > 0);

        // Create a valid handle for subsequent single-arg NULL checks
        assert_eq!(
            daw_studio_create(48_000.0, 120.0, 480, &mut handle),
            DAW_STATUS_OK
        );
        assert!(!handle.is_null());

        // destroy: NULL handle_ptr
        assert_eq!(daw_studio_destroy(ptr::null_mut()), DAW_STATUS_NULL_POINTER);

        // load_json: NULL handle and NULL json_ptr
        assert_eq!(
            daw_studio_load_json(ptr::null_mut(), json.as_ptr(), json.len()),
            DAW_STATUS_NULL_POINTER
        );
        assert_eq!(
            daw_studio_load_json(handle, ptr::null(), json.len()),
            DAW_STATUS_NULL_POINTER
        );

        // save_json: NULL handle, NULL out_ptr, NULL out_len
        assert_eq!(
            daw_studio_save_json(ptr::null(), &mut out_ptr, &mut out_len),
            DAW_STATUS_NULL_POINTER
        );
        assert_eq!(
            daw_studio_save_json(handle, ptr::null_mut(), &mut out_len),
            DAW_STATUS_NULL_POINTER
        );
        assert_eq!(
            daw_studio_save_json(handle, &mut out_ptr, ptr::null_mut()),
            DAW_STATUS_NULL_POINTER
        );

        // render_stereo: NULL handle, NULL left_ptr, NULL right_ptr
        assert_eq!(
            daw_studio_render_stereo(ptr::null_mut(), left.as_mut_ptr(), right.as_mut_ptr(), 16),
            DAW_STATUS_NULL_POINTER
        );
        assert_eq!(
            daw_studio_render_stereo(handle, ptr::null_mut(), right.as_mut_ptr(), 16),
            DAW_STATUS_NULL_POINTER
        );
        assert_eq!(
            daw_studio_render_stereo(handle, left.as_mut_ptr(), ptr::null_mut(), 16),
            DAW_STATUS_NULL_POINTER
        );

        // bounce_wav: NULL handle, NULL out_ptr, NULL out_len
        assert_eq!(
            daw_studio_bounce_wav(ptr::null_mut(), 0.1, &mut out_ptr, &mut out_len),
            DAW_STATUS_NULL_POINTER
        );
        assert_eq!(
            daw_studio_bounce_wav(handle, 0.1, ptr::null_mut(), &mut out_len),
            DAW_STATUS_NULL_POINTER
        );
        assert_eq!(
            daw_studio_bounce_wav(handle, 0.1, &mut out_ptr, ptr::null_mut()),
            DAW_STATUS_NULL_POINTER
        );

        assert_eq!(daw_studio_destroy(&mut handle), DAW_STATUS_OK);
    }
}

#[test]
fn hostile_unaligned_pointers_and_out_ptr_aliasing_rejected() {
    let mut handle: *mut DawStudioHandle = ptr::null_mut();
    let mut raw_buf = [0u8; 256];
    let mut left = [0.0_f64; 16];
    let mut right = [0.0_f64; 16];
    let mut out_ptr: *mut u8 = ptr::null_mut();
    let mut out_len: usize = 0;

    unsafe {
        // Misaligned out_handle
        let mis_out_handle = raw_buf.as_mut_ptr().add(1) as *mut *mut DawStudioHandle;
        assert_eq!(
            daw_studio_create(48_000.0, 120.0, 480, mis_out_handle),
            DAW_STATUS_INVALID_ARGUMENT
        );

        // Misaligned handle_ptr in destroy
        assert_eq!(
            daw_studio_destroy(mis_out_handle),
            DAW_STATUS_INVALID_ARGUMENT
        );

        // Valid create
        assert_eq!(
            daw_studio_create(48_000.0, 120.0, 480, &mut handle),
            DAW_STATUS_OK
        );

        // Misaligned inner handle in destroy must not free or crash
        let mut fake_misaligned_handle = (handle as usize).wrapping_add(1) as *mut DawStudioHandle;
        assert_eq!(
            daw_studio_destroy(&mut fake_misaligned_handle),
            DAW_STATUS_INVALID_ARGUMENT
        );
        assert!(!fake_misaligned_handle.is_null());

        // Misaligned handle in load/save/render/bounce
        let mis_handle = raw_buf.as_mut_ptr().add(1) as *mut DawStudioHandle;
        assert_eq!(
            daw_studio_load_json(mis_handle, b"{}".as_ptr(), 2),
            DAW_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(
            daw_studio_save_json(mis_handle, &mut out_ptr, &mut out_len),
            DAW_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(
            daw_studio_render_stereo(mis_handle, left.as_mut_ptr(), right.as_mut_ptr(), 16),
            DAW_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(
            daw_studio_bounce_wav(mis_handle, 0.1, &mut out_ptr, &mut out_len),
            DAW_STATUS_INVALID_ARGUMENT
        );

        // Misaligned left_ptr / right_ptr in render_stereo
        let mis_f64 = raw_buf.as_mut_ptr().add(1) as *mut f64;
        assert_eq!(
            daw_studio_render_stereo(handle, mis_f64, right.as_mut_ptr(), 4),
            DAW_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(
            daw_studio_render_stereo(handle, left.as_mut_ptr(), mis_f64, 4),
            DAW_STATUS_INVALID_ARGUMENT
        );

        // Misaligned out_ptr / out_len
        let mis_out_ptr = raw_buf.as_mut_ptr().add(1) as *mut *mut u8;
        let mis_out_len = raw_buf.as_mut_ptr().add(1) as *mut usize;
        assert_eq!(
            daw_studio_save_json(handle, mis_out_ptr, &mut out_len),
            DAW_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(
            daw_studio_save_json(handle, &mut out_ptr, mis_out_len),
            DAW_STATUS_INVALID_ARGUMENT
        );

        // Out-pointer aliasing (same address) in save_json and bounce_wav
        let mut aliased_slot: usize = 0xDEAD;
        let p_ptr = (&mut aliased_slot as *mut usize) as *mut *mut u8;
        let p_len = &mut aliased_slot as *mut usize;
        assert_eq!(
            daw_studio_save_json(handle, p_ptr, p_len),
            DAW_STATUS_INVALID_ARGUMENT
        );
        assert_eq!(
            daw_studio_bounce_wav(handle, 0.1, p_ptr, p_len),
            DAW_STATUS_INVALID_ARGUMENT
        );

        // Partial byte-range overlap between out_ptr and out_len (on >= 8-byte aligned buffer)
        #[repr(align(16))]
        struct AlignedBytes([u8; 32]);
        let mut aligned = AlignedBytes([0u8; 32]);
        let base = aligned.0.as_mut_ptr();
        let partial_ptr = base as *mut *mut u8;
        let partial_len = base.add(4) as *mut usize;
        if (partial_len as usize).is_multiple_of(std::mem::align_of::<usize>()) {
            assert_eq!(
                daw_studio_save_json(handle, partial_ptr, partial_len),
                DAW_STATUS_INVALID_ARGUMENT
            );
        }

        assert_eq!(daw_studio_destroy(&mut handle), DAW_STATUS_OK);
    }
}

#[test]
fn hostile_overlapping_and_disjoint_stereo_buffers() {
    let mut handle: *mut DawStudioHandle = ptr::null_mut();
    let mut buf = [0.0_f64; 16];

    unsafe {
        assert_eq!(
            daw_studio_create(48_000.0, 120.0, 480, &mut handle),
            DAW_STATUS_OK
        );

        // Exact overlap: left == right
        assert_eq!(
            daw_studio_render_stereo(handle, buf.as_mut_ptr(), buf.as_mut_ptr(), 8),
            DAW_STATUS_OVERLAPPING_BUFFERS
        );

        // Partial forward overlap: [0..8) and [4..12)
        assert_eq!(
            daw_studio_render_stereo(handle, buf.as_mut_ptr(), buf.as_mut_ptr().add(4), 8),
            DAW_STATUS_OVERLAPPING_BUFFERS
        );

        // Partial backward overlap: [4..12) and [0..8)
        assert_eq!(
            daw_studio_render_stereo(handle, buf.as_mut_ptr().add(4), buf.as_mut_ptr(), 8),
            DAW_STATUS_OVERLAPPING_BUFFERS
        );

        // Exact adjacent disjoint slices: [0..8) and [8..16) -> MUST succeed!
        assert_eq!(
            daw_studio_render_stereo(handle, buf.as_mut_ptr(), buf.as_mut_ptr().add(8), 8),
            DAW_STATUS_OK
        );
        assert_eq!(read_last_error_string().0, 0);

        assert_eq!(daw_studio_destroy(&mut handle), DAW_STATUS_OK);
    }
}

#[test]
fn hostile_oversized_lengths_wraparound_utf8_and_interior_nul() {
    let mut handle: *mut DawStudioHandle = ptr::null_mut();
    let mut left = [0.0_f64; 8];
    let mut right = [0.0_f64; 8];
    let valid_json = sample_project_json();

    unsafe {
        assert_eq!(
            daw_studio_create(48_000.0, 120.0, 480, &mut handle),
            DAW_STATUS_OK
        );
        assert_eq!(
            daw_studio_load_json(handle, valid_json.as_ptr(), valid_json.len()),
            DAW_STATUS_OK
        );

        // Oversized & zero frame counts
        assert_eq!(
            daw_studio_render_stereo(handle, left.as_mut_ptr(), right.as_mut_ptr(), 0),
            DAW_STATUS_LIMIT_EXCEEDED
        );
        assert_eq!(
            daw_studio_render_stereo(
                handle,
                left.as_mut_ptr(),
                right.as_mut_ptr(),
                MAX_BLOCK_FRAMES + 1
            ),
            DAW_STATUS_LIMIT_EXCEEDED
        );
        assert_eq!(
            daw_studio_render_stereo(handle, left.as_mut_ptr(), right.as_mut_ptr(), usize::MAX),
            DAW_STATUS_LIMIT_EXCEEDED
        );

        // Wraparound stereo output address range (8-byte aligned near usize::MAX)
        let wrap_ptr = ((usize::MAX - 15) & !0x7usize) as *mut f64;
        assert_eq!(
            daw_studio_render_stereo(handle, wrap_ptr, right.as_mut_ptr(), 4),
            DAW_STATUS_INVALID_ARGUMENT
        );

        // Oversized & tiny json_len
        assert_eq!(
            daw_studio_load_json(handle, b"{}".as_ptr(), 0),
            DAW_STATUS_LIMIT_EXCEEDED
        );
        assert_eq!(
            daw_studio_load_json(handle, b"{}".as_ptr(), 1),
            DAW_STATUS_LIMIT_EXCEEDED
        );
        assert_eq!(
            daw_studio_load_json(handle, b"{}".as_ptr(), MAX_PROJECT_BYTES + 1),
            DAW_STATUS_LIMIT_EXCEEDED
        );
        assert_eq!(
            daw_studio_load_json(handle, b"{}".as_ptr(), usize::MAX),
            DAW_STATUS_LIMIT_EXCEEDED
        );

        // Wraparound json_ptr + json_len
        let wrap_json_ptr = (usize::MAX - 4) as *const u8;
        assert_eq!(
            daw_studio_load_json(handle, wrap_json_ptr, 16),
            DAW_STATUS_INVALID_ARGUMENT
        );

        // Invalid UTF-8
        let bad_utf8 = [0xFFu8, 0xFE, 0xFD, 0xFC];
        assert_eq!(
            daw_studio_load_json(handle, bad_utf8.as_ptr(), bad_utf8.len()),
            DAW_STATUS_INVALID_UTF8
        );

        // Interior NUL (CWE-20)
        let nul_json = b"{\"id\":\"bad\0id\"}";
        assert_eq!(
            daw_studio_load_json(handle, nul_json.as_ptr(), nul_json.len()),
            DAW_STATUS_INVALID_ARGUMENT
        );

        // Syntax / engine error
        let syntax_err = b"{not valid json}";
        assert_eq!(
            daw_studio_load_json(handle, syntax_err.as_ptr(), syntax_err.len()),
            DAW_STATUS_ENGINE_ERROR
        );

        // Transactional check: prior valid session must remain intact after all failed loads!
        let mut saved_ptr: *mut u8 = ptr::null_mut();
        let mut saved_len: usize = 0;
        assert_eq!(
            daw_studio_save_json(handle, &mut saved_ptr, &mut saved_len),
            DAW_STATUS_OK
        );
        let saved_bytes = std::slice::from_raw_parts(saved_ptr, saved_len);
        assert_eq!(saved_bytes, valid_json.as_bytes());
        daw_studio_free_bytes(saved_ptr, saved_len);

        assert_eq!(daw_studio_destroy(&mut handle), DAW_STATUS_OK);
    }
}

#[test]
fn double_destroy_and_free_bytes_noop_and_last_error_truncation() {
    let mut handle: *mut DawStudioHandle = ptr::null_mut();
    let mut err_buf = [0 as c_char; 8];

    unsafe {
        // Trigger an error and inspect last_error handling
        assert_eq!(
            daw_studio_create(100.0, 120.0, 480, &mut handle),
            DAW_STATUS_INVALID_ARGUMENT
        );
        assert!(handle.is_null());

        // NULL / buf_cap == 0 / wrapping buffer must return 0
        assert_eq!(daw_studio_last_error(ptr::null_mut(), 64), 0);
        assert_eq!(daw_studio_last_error(err_buf.as_mut_ptr(), 0), 0);
        assert_eq!(
            daw_studio_last_error((usize::MAX - 2) as *mut c_char, 8),
            0
        );

        // buf_cap == 1 writes only NUL and returns full error length
        let mut one = [99 as c_char; 1];
        let full_len = daw_studio_last_error(one.as_mut_ptr(), 1);
        assert!(full_len > 8);
        assert_eq!(one[0], 0);

        // Bounded truncation copies 7 chars + NUL and returns full error length
        let full_len_2 = daw_studio_last_error(err_buf.as_mut_ptr(), err_buf.len());
        assert_eq!(full_len_2, full_len);
        assert_eq!(err_buf[7], 0);
        let truncated = CStr::from_ptr(err_buf.as_ptr()).to_str().unwrap();
        assert_eq!(truncated.len(), 7);

        // Create succeeds and clears last_error
        assert_eq!(
            daw_studio_create(48_000.0, 120.0, 480, &mut handle),
            DAW_STATUS_OK
        );
        assert!(!handle.is_null());
        assert_eq!(read_last_error_string(), (0, String::new()));

        // Double-destroy safety: first destroy nulls handle, second is OK no-op
        assert_eq!(daw_studio_destroy(&mut handle), DAW_STATUS_OK);
        assert!(handle.is_null());
        assert_eq!(daw_studio_destroy(&mut handle), DAW_STATUS_OK);
        assert!(handle.is_null());

        // free_bytes safe no-ops
        daw_studio_free_bytes(ptr::null_mut(), 0);
        daw_studio_free_bytes(ptr::null_mut(), 4096);
        let mut dummy = 42u8;
        daw_studio_free_bytes(&mut dummy, 0);
        daw_studio_free_bytes(&mut dummy, MAX_FFI_ALLOC_BYTES + 1);
        daw_studio_free_bytes((usize::MAX - 4) as *mut u8, 16);
    }
}

#[test]
fn full_create_load_save_render_bounce_decode_destroy_roundtrip() {
    let mut handle: *mut DawStudioHandle = ptr::null_mut();
    let project_json = sample_project_json();

    unsafe {
        assert_eq!(
            daw_studio_create(48_000.0, 120.0, 480, &mut handle),
            DAW_STATUS_OK
        );
        assert_eq!(
            daw_studio_load_json(handle, project_json.as_ptr(), project_json.len()),
            DAW_STATUS_OK
        );

        // Save JSON roundtrip
        let mut json_out_ptr: *mut u8 = ptr::null_mut();
        let mut json_out_len: usize = 0;
        assert_eq!(
            daw_studio_save_json(handle, &mut json_out_ptr, &mut json_out_len),
            DAW_STATUS_OK
        );
        assert!(!json_out_ptr.is_null());
        let saved_json =
            std::str::from_utf8(std::slice::from_raw_parts(json_out_ptr, json_out_len))
                .expect("valid utf8");
        assert_eq!(saved_json, project_json);
        daw_studio_free_bytes(json_out_ptr, json_out_len);

        // Render stereo block (4096 frames) and check audio hygiene
        let mut left = vec![0.0_f64; 4_096];
        let mut right = vec![0.0_f64; 4_096];
        assert_eq!(
            daw_studio_render_stereo(handle, left.as_mut_ptr(), right.as_mut_ptr(), left.len()),
            DAW_STATUS_OK
        );
        let mut peak_l = 0.0_f64;
        let mut peak_r = 0.0_f64;
        for (&l, &r) in left.iter().zip(right.iter()) {
            assert!(l.is_finite() && (-1.0..=1.0).contains(&l));
            assert!(r.is_finite() && (-1.0..=1.0).contains(&r));
            assert!(l == 0.0 || l.abs() >= SUBNORMAL_THRESHOLD);
            assert!(r == 0.0 || r.abs() >= SUBNORMAL_THRESHOLD);
            assert_ne!(l.to_bits(), (-0.0_f64).to_bits());
            assert_ne!(r.to_bits(), (-0.0_f64).to_bits());
            peak_l = peak_l.max(l.abs());
            peak_r = peak_r.max(r.abs());
        }
        assert!(peak_l > 1.0e-4 && peak_r > 1.0e-4);

        // Bounce WAV (0.25s @ 48 kHz = 12,000 stereo frames = 24,000 samples)
        let mut wav_ptr: *mut u8 = ptr::null_mut();
        let mut wav_len: usize = 0;
        assert_eq!(
            daw_studio_bounce_wav(handle, 0.25, &mut wav_ptr, &mut wav_len),
            DAW_STATUS_OK
        );
        assert!(!wav_ptr.is_null());
        assert!(wav_len > 44);
        let wav_bytes = std::slice::from_raw_parts(wav_ptr, wav_len);
        let parsed = from_wav_bytes(wav_bytes).expect("valid RIFF/WAVE");
        assert_eq!(parsed.format().channel_count(), 2);
        assert_eq!(parsed.format().sample_rate_hz(), 48_000.0);
        assert_eq!(parsed.samples().len(), 12_000 * 2);
        assert!(parsed.samples().iter().any(|&s| s.abs() > 10));
        daw_studio_free_bytes(wav_ptr, wav_len);

        // Invalid bounce durations
        assert_eq!(
            daw_studio_bounce_wav(handle, f64::NAN, &mut wav_ptr, &mut wav_len),
            DAW_STATUS_INVALID_ARGUMENT
        );
        assert!(wav_ptr.is_null());
        assert_eq!(wav_len, 0);

        assert_eq!(
            daw_studio_bounce_wav(handle, 601.0, &mut wav_ptr, &mut wav_len),
            DAW_STATUS_LIMIT_EXCEEDED
        );
        assert!(wav_ptr.is_null());
        assert_eq!(wav_len, 0);

        assert_eq!(daw_studio_destroy(&mut handle), DAW_STATUS_OK);
        assert!(handle.is_null());
    }
}

#[test]
fn pbt_random_malformed_json_never_panics_or_corrupts_session() {
    let mut rng = SplitMix64::new(0xDA07_FF10_0000_0042);
    let mut handle: *mut DawStudioHandle = ptr::null_mut();
    let base_json = sample_project_json();

    unsafe {
        assert_eq!(
            daw_studio_create(48_000.0, 120.0, 480, &mut handle),
            DAW_STATUS_OK
        );
        assert_eq!(
            daw_studio_load_json(handle, base_json.as_ptr(), base_json.len()),
            DAW_STATUS_OK
        );

        for _ in 0..128 {
            let len = (rng.next_u64() % 256) as usize;
            let mut payload = vec![0u8; len];
            for b in &mut payload {
                *b = (rng.next_u64() & 0xFF) as u8;
            }
            let status = daw_studio_load_json(handle, payload.as_ptr(), payload.len());
            assert_ne!(status, 7 /* DAW_STATUS_PANIC */);
            if status != DAW_STATUS_OK {
                assert!(read_last_error_string().0 > 0);
            }
        }

        // Session must still match original valid project after 128 hostile payloads
        let mut out_ptr: *mut u8 = ptr::null_mut();
        let mut out_len: usize = 0;
        assert_eq!(
            daw_studio_save_json(handle, &mut out_ptr, &mut out_len),
            DAW_STATUS_OK
        );
        let saved = std::slice::from_raw_parts(out_ptr, out_len);
        assert_eq!(saved, base_json.as_bytes());
        daw_studio_free_bytes(out_ptr, out_len);

        assert_eq!(daw_studio_destroy(&mut handle), DAW_STATUS_OK);
    }
}

#[test]
fn hostile_destroy_overlapping_handle_ptr_and_last_error_overlap_guard() {
    use daw_studio_ffi::{check_no_overlap, FfiStatus};

    #[repr(align(16))]
    struct AlignedHandleBlock([u8; std::mem::size_of::<DawStudioHandle>() + 32]);

    let mut block = AlignedHandleBlock([0u8; std::mem::size_of::<DawStudioHandle>() + 32]);
    let base = block.0.as_mut_ptr();
    unsafe {
        let fake_raw = base as *mut DawStudioHandle;
        let overlapping_slot = base.add(std::mem::align_of::<*mut DawStudioHandle>())
            as *mut *mut DawStudioHandle;
        *overlapping_slot = fake_raw;

        assert_eq!(
            daw_studio_destroy(overlapping_slot),
            DAW_STATUS_OVERLAPPING_BUFFERS
        );
        // Must NOT overwrite caller slot or free on overlap rejection.
        assert_eq!(*overlapping_slot, fake_raw);
        let (err_len, err_msg) = read_last_error_string();
        assert!(err_len > 0);
        assert!(err_msg.contains("overlaps"));
    }

    // Verify disjointness helper for last_error copy ranges
    assert_eq!(
        check_no_overlap(0x2000, 32, 0x2010, 64),
        Err(FfiStatus::OverlappingBuffers)
    );
    assert_eq!(check_no_overlap(0x2000, 32, 0x2020, 64), Ok(true));
}
