//! Exact integer image metrics and the tolerance table (IC19 section 3a).
//!
//! Two numbers are needed. A decoder that upsamples chroma by copying the
//! nearest sample, or that shifts one MCU row, can have a small **mean**
//! difference on a mostly smooth picture while being badly wrong in places;
//! the **maximum** catches that. A maximum alone would accept a decoder that
//! is off by the limit on every pixel; the mean catches that.

use gallery_corpus::Format;
use pixel_container::PixelContainer;

/// Why two images cannot be compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareError {
    /// Different widths or heights.
    Size,
    /// A buffer is not `width * height * 4` bytes long.
    Buffer,
}

/// The difference between two same-sized RGBA images.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Metrics {
    /// Largest absolute difference of any channel.
    pub max: u8,
    /// Sum of absolute differences over all channels.
    pub sum: u64,
    /// Number of channels compared.
    pub samples: u64,
    /// First differing pixel in raster order.
    pub first_difference: Option<(u32, u32)>,
}

/// The pass rule: `max <= max_channel` and, unless the images are identical,
/// `sum / samples < mean_numerator / mean_denominator`. All in integers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tolerance {
    /// Largest allowed channel difference.
    pub max_channel: u8,
    /// Numerator of the mean bound.
    pub mean_numerator: u64,
    /// Denominator of the mean bound.
    pub mean_denominator: u64,
}

impl Tolerance {
    /// Whether the metrics pass.
    pub fn allows(&self, metrics: &Metrics) -> bool {
        if metrics.max == 0 {
            return true;
        }
        let left = u128::from(metrics.sum).saturating_mul(u128::from(self.mean_denominator));
        let right = u128::from(metrics.samples).saturating_mul(u128::from(self.mean_numerator));
        metrics.max <= self.max_channel && left < right
    }
}

/// The reviewed table. A tolerance is never widened to make a failure pass.
///
/// | format | max | mean | why |
/// |---|---|---|---|
/// | JPEG | 3 | < 0.6 | IDCT and upsampling rounding differ between decoders |
/// | GIF | 0 | 0 | lossless |
/// | PNG | 0 | 0 | lossless |
pub fn tolerance_for(format: Format) -> Tolerance {
    match format {
        Format::Jpeg => Tolerance {
            max_channel: 3,
            mean_numerator: 6,
            mean_denominator: 10,
        },
        Format::Gif | Format::Png => Tolerance {
            max_channel: 0,
            mean_numerator: 0,
            mean_denominator: 1,
        },
    }
}

/// Whether `data` has exactly the length the dimensions claim.
pub fn buffer_is_consistent(image: &PixelContainer) -> bool {
    u64::from(image.width)
        .checked_mul(u64::from(image.height))
        .and_then(|pixels| pixels.checked_mul(4))
        .and_then(|bytes| usize::try_from(bytes).ok())
        == Some(image.data.len())
}

/// Measures the difference between `ours` and `theirs`.
pub fn compare(ours: &PixelContainer, theirs: &PixelContainer) -> Result<Metrics, CompareError> {
    if (ours.width, ours.height) != (theirs.width, theirs.height) {
        return Err(CompareError::Size);
    }
    if !(buffer_is_consistent(ours) && buffer_is_consistent(theirs)) {
        return Err(CompareError::Buffer);
    }
    let mut metrics = Metrics::default();
    for (index, (&a, &b)) in (0u64..).zip(ours.data.iter().zip(&theirs.data)) {
        let difference = a.abs_diff(b);
        metrics.max = metrics.max.max(difference);
        metrics.sum = metrics.sum.saturating_add(u64::from(difference));
        metrics.samples = metrics.samples.saturating_add(1);
        if difference != 0 && metrics.first_difference.is_none() {
            let pixel = index >> 2;
            let width = u64::from(ours.width);
            metrics.first_difference = pixel
                .checked_rem(width)
                .zip(pixel.checked_div(width))
                .and_then(|(x, y)| u32::try_from(x).ok().zip(u32::try_from(y).ok()));
        }
    }
    Ok(metrics)
}
