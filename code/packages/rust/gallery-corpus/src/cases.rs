//! What the P0 corpus must contain.
//!
//! The manifest says what **is** there; this module says what **must** be
//! there, so a fixture cannot be dropped without a test noticing.
//!
//! JPEG is a full cross product, 6 x 3 x 4 = 72 files:
//!
//! | axis | values | why |
//! |---|---|---|
//! | sampling | 4:4:4, 4:2:2, 4:4:0, 4:2:0, 4:1:1, grey | chroma upsampling and MCU geometry |
//! | restart | none, every MCU, every MCU row | DC predictor reset and bit alignment |
//! | size | 1x1, 9x7, 17x16, 33x29 | partial blocks and partial MCUs |

/// Chroma layouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sampling {
    /// No subsampling.
    S444,
    /// Half horizontal chroma.
    S422,
    /// Half vertical chroma.
    S440,
    /// Half in both directions, what cameras write.
    S420,
    /// Quarter horizontal chroma.
    S411,
    /// One component.
    Grey,
}

/// Restart marker placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restart {
    /// No markers.
    None,
    /// One marker per MCU (`cjpeg -restart 1B`).
    EveryMcu,
    /// One marker per MCU row (`cjpeg -restart 1`).
    EveryRow,
}

/// Every sampling in matrix order.
pub const SAMPLINGS: [Sampling; 6] = [
    Sampling::S444,
    Sampling::S422,
    Sampling::S440,
    Sampling::S420,
    Sampling::S411,
    Sampling::Grey,
];
/// Every restart placement in matrix order.
pub const RESTARTS: [Restart; 3] = [Restart::None, Restart::EveryMcu, Restart::EveryRow];
/// Every JPEG size in matrix order.
pub const JPEG_SIZES: [(u32, u32); 4] = [(1, 1), (9, 7), (17, 16), (33, 29)];

/// One cell of the JPEG matrix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JpegCase {
    /// Chroma layout.
    pub sampling: Sampling,
    /// Restart placement.
    pub restart: Restart,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

impl JpegCase {
    fn sampling_tag(self) -> &'static str {
        match self.sampling {
            Sampling::S444 => "444",
            Sampling::S422 => "422",
            Sampling::S440 => "440",
            Sampling::S420 => "420",
            Sampling::S411 => "411",
            Sampling::Grey => "grey",
        }
    }

    fn restart_tag(self) -> &'static str {
        match self.restart {
            Restart::None => "r0",
            Restart::EveryMcu => "rmcu",
            Restart::EveryRow => "rrow",
        }
    }

    /// The case id, for example `jpeg-420-rmcu-9x7`.
    pub fn id(self) -> String {
        format!(
            "jpeg-{}-{}-{}x{}",
            self.sampling_tag(),
            self.restart_tag(),
            self.width,
            self.height
        )
    }

    /// The id of the same picture without restart markers, if this has them.
    pub fn twin_id(self) -> Option<String> {
        (self.restart != Restart::None).then(|| {
            Self {
                restart: Restart::None,
                ..self
            }
            .id()
        })
    }

    /// The `cjpeg` arguments that produce this cell (quality 90).
    pub fn cjpeg_args(self) -> Vec<&'static str> {
        let mut args = vec!["-quality", "90"];
        args.extend(match self.sampling {
            Sampling::S444 => ["-sample", "1x1"].as_slice(),
            Sampling::S422 => ["-sample", "2x1"].as_slice(),
            Sampling::S440 => ["-sample", "1x2"].as_slice(),
            Sampling::S420 => ["-sample", "2x2"].as_slice(),
            Sampling::S411 => ["-sample", "4x1"].as_slice(),
            Sampling::Grey => ["-grayscale"].as_slice(),
        });
        args.extend(match self.restart {
            Restart::None => [].as_slice(),
            Restart::EveryMcu => ["-restart", "1B"].as_slice(),
            Restart::EveryRow => ["-restart", "1"].as_slice(),
        });
        args
    }
}

/// All 72 JPEG cases.
pub fn jpeg_matrix() -> Vec<JpegCase> {
    let mut cases = Vec::new();
    for sampling in SAMPLINGS {
        for restart in RESTARTS {
            for (width, height) in JPEG_SIZES {
                cases.push(JpegCase {
                    sampling,
                    restart,
                    width,
                    height,
                });
            }
        }
    }
    cases
}

/// How a GIF source picture is filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// Seeded noise over `colours` grey levels.
    Noise,
    /// Pixel index modulo `colours`.
    Ramp,
    /// One level everywhere.
    Solid,
}

/// One GIF case. The LZW decoder starts with codes of `log2(colours) + 1`
/// bits and widens as its table grows, so noise of increasing size crosses
/// every width up to 12 bits and then fills the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GifCase {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Number of grey levels, 2 to 256.
    pub colours: u16,
    /// Fill pattern.
    pub fill: Fill,
}

impl GifCase {
    /// A case from its parts.
    pub const fn new(width: u32, height: u32, colours: u16, fill: Fill) -> Self {
        Self {
            width,
            height,
            colours,
            fill,
        }
    }

    /// The case id, for example `gif-noise-4c-4x16`.
    pub fn id(self) -> String {
        let fill = match self.fill {
            Fill::Noise => "noise",
            Fill::Ramp => "ramp",
            Fill::Solid => "solid",
        };
        format!(
            "gif-{fill}-{}c-{}x{}",
            self.colours, self.width, self.height
        )
    }
}

/// GIF behaviour a reference decoder can easily get wrong, so each has a
/// fixture: a transparent colour, and a second frame. The animated case is
/// listed in the manifest as not supported; its reference is the first frame.
/// Both files are written by Pillow (see the fixtures README).
pub const GIF_BEHAVIOUR_CASES: [&str; 2] = ["gif-transparent-4c-9x7", "gif-animated-4c-9x7"];

/// The GIF cases: tiny pictures, then every width boundary.
pub const GIF_CASES: [GifCase; 11] = [
    GifCase::new(1, 1, 2, Fill::Solid),
    GifCase::new(9, 7, 2, Fill::Noise),
    GifCase::new(4, 16, 4, Fill::Noise),
    GifCase::new(4, 100, 4, Fill::Noise),
    GifCase::new(4, 200, 4, Fill::Noise),
    GifCase::new(64, 100, 4, Fill::Noise),
    GifCase::new(16, 16, 16, Fill::Ramp),
    GifCase::new(32, 32, 256, Fill::Noise),
    GifCase::new(48, 48, 256, Fill::Noise),
    GifCase::new(100, 100, 256, Fill::Noise),
    GifCase::new(64, 64, 4, Fill::Solid),
];
