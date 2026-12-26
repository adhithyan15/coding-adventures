//! # The scenes the testbench replays
//!
//! A *scene* is one golden shader (GPU00 section 8), run from reset for some whole frames.
//!
//! | scene | shader | frames (`f`) | what it shows |
//! |---|---|---|---|
//! | `S3` | checkerboard | 0 | lanes diverge inside **every** group (the mask), colour from `x` and `y` |
//! | `S5` | moving ramp | 0, 1, 1 | the frame counter moves, `frm` marks it, and `hold` (raised at the start of frame 1) keeps frame 2 at `f = 1` |
//!
//! `S5` uses no `y`, so three frames of it cost few distinct lines.

use crate::model::Vectors;
use ingotg1_isa::reference::Golden;

/// One scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scene {
    /// The golden shader.
    pub shader: Golden,
    /// The frame number each simulated frame must show.
    pub frames: &'static [u8],
    /// The frame at whose first clock `hold` (`uio_in[6]`) goes high, if any.
    pub hold_from: Option<usize>,
}

/// The scenes, in testbench order.  The first is also the one a gate-level run replays.
pub const SCENES: [Scene; 2] = [
    Scene {
        shader: Golden::S3,
        frames: &[0],
        hold_from: None,
    },
    Scene {
        shader: Golden::S5,
        frames: &[0, 1, 1],
        hold_from: Some(1),
    },
];

impl Scene {
    /// The name used for the files and the test case (`s3`, `s5`).
    pub fn name(&self) -> String {
        self.shader.name().to_ascii_lowercase()
    }

    /// The Rust model's vectors for this scene.
    pub fn vectors(&self) -> Vectors {
        Vectors::new(self.shader, self.frames)
    }

    /// The external ROM (the rotated image of spec 3.3), one hex byte per line.
    pub fn rom_text(&self) -> String {
        self.shader
            .image()
            .rom_image()
            .iter()
            .map(|b| format!("{b:02x}\n"))
            .collect()
    }
}
