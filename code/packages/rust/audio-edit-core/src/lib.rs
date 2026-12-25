//! # Non-Destructive Audio Clip Editor Core (`AUD01`)
//!
//! `audio-edit-core` provides a pure, deterministic, `#![forbid(unsafe_code)]`,
//! `#![warn(rust_2018_idioms)]` non-destructive piece-table audio editor:
//!
//! - **Immutable Backing Buffers (`buffer`)**: [`AudioSource`] validates finite
//!   FTZ-canonicalized samples, uniform channel counts (`1..=16`), and sample rates
//!   (`[8000, 384000]` Hz), referenced via opaque [`BufferId`] handles.
//! - **Piece-Table Timeline (`edit`, `document`)**: [`AudioDocument`] manages
//!   [`AudioPiece::Source`], [`AudioPiece::Silence`], and [`AudioPiece::Crossfade`]
//!   spans with checked `u64` arithmetic, automatic coalescing, and strict
//!   resource caps (`MAX_BUFFERS = 4096`, `MAX_PIECES = 65536`,
//!   `MAX_TOTAL_FRAMES = 2^28`, `MAX_UNDO_DEPTH = 256`).
//! - **Transactional Edits & Bounded Undo/Redo**: `cut`, `copy`, `paste`, `split`,
//!   `trim`, `silence`, `reverse`, `invert`, `apply_fade`, `crossfade_join`,
//!   `snap_to_zero_crossing`, `undo`, and `redo` commit atomically and leave the
//!   document unmodified on any error.
//! - **Render & WAV Export (`render`)**: `render_range` returns bounded finite FTZ
//!   `f64` channels (`<= MAX_RENDER_FRAMES`) and `export_wav_bytes` serializes
//!   canonical RIFF/WAVE bytes via `pcm-audio`.
//! - **Exact-Domain Warrant Operations (`warrant_ops`)**: 8 pure integer-domain
//!   validation and boundary functions formalized in `code/specs/audio-edit-core.warrant`.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod buffer;
pub mod capabilities;
pub mod document;
pub mod edit;
pub mod error;
pub mod render;
pub mod warrant_ops;

pub use buffer::{AudioSource, BufferId};
pub use document::AudioDocument;
pub use edit::{AudioClipboard, AudioPiece, CrossfadeCurve, FadeKind, SourceSpan};
pub use error::{
    canonicalize_sample, validate_channel_count, validate_gain, validate_sample_rate, EditError,
    MAX_BUFFERS, MAX_CHANNELS, MAX_GAIN, MAX_PIECES, MAX_RENDER_FRAMES, MAX_RENDER_WORK_FRAMES,
    MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_RATE_HZ, MAX_SNAP_WINDOW, MAX_TOTAL_FRAMES, MAX_UNDO_DEPTH,
    MAX_XFADE_DEPTH, MAX_XFADE_FRAMES, MIN_CHANNELS, MIN_SAMPLE_RATE_HZ, SUBNORMAL_THRESHOLD,
};
pub use warrant_ops::{
    cut_length_after, paste_length_after, snap_window_bounds, split_piece_bounds,
    validate_piece_budget_u64, validate_range_u64, validate_undo_depth_u64, validate_xfade_u64,
    FrameCount, PieceCount, UndoStep,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp_source(sr: u32, frames: usize) -> AudioSource {
        let mut ch0 = Vec::with_capacity(frames);
        let mut ch1 = Vec::with_capacity(frames);
        for i in 0..frames {
            let v = -0.8 + 1.6 * (i as f64) / ((frames.max(2) - 1) as f64);
            ch0.push(v);
            ch1.push(-v);
        }
        AudioSource::new(sr, vec![ch0, ch1]).unwrap()
    }

    #[test]
    fn non_destructive_cut_copy_paste_split_trim_and_undo_redo() {
        let src = ramp_source(48_000, 100);
        let orig_channels = src.channels().to_vec();
        let mut doc = AudioDocument::from_source(src).unwrap();
        assert_eq!(doc.total_frames(), 100);
        assert_eq!(doc.piece_count(), 1);

        doc.split(40).unwrap();
        assert_eq!(doc.piece_count(), 2);
        assert_eq!(doc.total_frames(), 100);

        let clip = doc.copy(10, 20).unwrap();
        assert_eq!(clip.len_frames(), 20);

        let cut_clip = doc.cut(20, 30).unwrap();
        assert_eq!(cut_clip.len_frames(), 30);
        assert_eq!(doc.total_frames(), 70);

        doc.paste(10, &clip).unwrap();
        assert_eq!(doc.total_frames(), 90);

        doc.trim(5, 50).unwrap();
        assert_eq!(doc.total_frames(), 50);

        // Undo back through trim, paste, cut, split.
        doc.undo().unwrap();
        assert_eq!(doc.total_frames(), 90);
        doc.undo().unwrap();
        assert_eq!(doc.total_frames(), 70);
        doc.undo().unwrap();
        assert_eq!(doc.total_frames(), 100);
        doc.undo().unwrap();
        assert_eq!(doc.piece_count(), 1);
        assert!(doc.undo().is_err());

        // Redo forward to trimmed state, then edit clears redo.
        doc.redo().unwrap();
        doc.redo().unwrap();
        assert_eq!(doc.total_frames(), 70);
        doc.silence(0, 10).unwrap();
        assert_eq!(doc.redo_depth(), 0);
        assert!(doc.redo().is_err());

        // Backing source remains completely untouched.
        assert_eq!(
            doc.get_source(BufferId(0)).unwrap().channels(),
            orig_channels.as_slice()
        );
    }

    #[test]
    fn reverse_invert_fades_crossfade_join_and_wav_export() {
        let s1 = AudioSource::new(48_000, vec![vec![0.2, 0.4, 0.6, 0.8]]).unwrap();
        let s2 = AudioSource::new(48_000, vec![vec![-0.8, -0.6, -0.4, -0.2]]).unwrap();
        let mut doc = AudioDocument::from_source(s1).unwrap();
        doc.append_source(s2).unwrap();
        assert_eq!(doc.total_frames(), 8);

        doc.invert(0, 4).unwrap();
        let r_inv = doc.render_range(0, 4).unwrap();
        assert_eq!(r_inv[0], vec![-0.2, -0.4, -0.6, -0.8]);

        doc.reverse(0, 4).unwrap();
        let r_rev = doc.render_range(0, 4).unwrap();
        assert_eq!(r_rev[0], vec![-0.8, -0.6, -0.4, -0.2]);

        doc.apply_fade(0, 4, FadeKind::FadeIn, CrossfadeCurve::Linear)
            .unwrap();
        let r_fade = doc.render_range(0, 4).unwrap();
        assert_eq!(r_fade[0][0], 0.0);

        doc.crossfade_join(4, 2, CrossfadeCurve::EqualPower)
            .unwrap();
        assert_eq!(doc.total_frames(), 6);

        let wav = doc.export_wav_bytes(0, 6).unwrap();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        let decoded = pcm_audio::from_wav_bytes(&wav).unwrap();
        assert_eq!(decoded.sample_count(), 6);
    }

    #[test]
    fn snap_to_zero_crossing_deterministic_tie_break() {
        // Zero crossing between frame 2 (+0.5) and 3 (-0.5), and exact zero at frame 7.
        let src = AudioSource::new(
            48_000,
            vec![vec![0.5, 0.5, 0.5, -0.5, -0.5, -0.5, -0.5, 0.0, 0.4]],
        )
        .unwrap();
        let doc = AudioDocument::from_source(src).unwrap();
        assert_eq!(doc.snap_to_zero_crossing(4, 4).unwrap(), 3);
        assert_eq!(doc.snap_to_zero_crossing(6, 4).unwrap(), 7);

        // Symmetric tie: exact zeros at frame 1 and frame 5, query at frame 3 -> picks smaller (1).
        let tie_src =
            AudioSource::new(48_000, vec![vec![0.5, 0.0, 0.5, 0.5, 0.5, 0.0, 0.5]]).unwrap();
        let tie_doc = AudioDocument::from_source(tie_src).unwrap();
        assert_eq!(tie_doc.snap_to_zero_crossing(3, 4).unwrap(), 1);
    }
}
