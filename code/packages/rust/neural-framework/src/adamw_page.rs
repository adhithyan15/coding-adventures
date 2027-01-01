//! NN41c binary32 AdamW updates for caller-owned pages.

use std::fmt;

/// One weight and its uncorrected optimizer moments.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdamWCell {
    /// Trainable parameter.
    pub weight: f32,
    /// Uncorrected first moment.
    pub mean: f32,
    /// Uncorrected second moment.
    pub variance: f32,
}

/// Scalars shared by every page in a single optimizer step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdamWStep {
    /// Nonnegative learning rate.
    pub learning_rate: f32,
    /// Nonnegative decoupled weight decay.
    pub weight_decay: f32,
    /// Positive denominator stabilizer.
    pub epsilon: f32,
    /// First-moment decay in `[0, 1)`.
    pub beta1: f32,
    /// Second-moment decay in `[0, 1)`.
    pub beta2: f32,
    /// First beta power, already advanced for this step.
    pub beta1_power: f32,
    /// Second beta power, already advanced for this step.
    pub beta2_power: f32,
}

/// Why an AdamW page was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdamWError {
    /// State and gradient slices have different lengths.
    Shape,
    /// A step scalar falls outside the admitted domain.
    Scalars,
    /// A cell or intermediate arithmetic result falls outside the admitted domain.
    Arithmetic,
}

impl fmt::Display for AdamWError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Shape => "AdamW page and gradient lengths differ",
            Self::Scalars => "AdamW step scalars are outside the admitted domain",
            Self::Arithmetic => "AdamW page has invalid input or arithmetic",
        })
    }
}

impl std::error::Error for AdamWError {}

/// Apply one binary32 AdamW step in place, preserving all page bits on refusal.
///
/// The caller supplies already-advanced beta powers and owns publication across
/// pages. Equal empty slices are valid when the scalars are valid.
pub fn apply_adamw_page(
    page: &mut [AdamWCell],
    gradient: &[f32],
    step: AdamWStep,
) -> Result<(), AdamWError> {
    if page.len() != gradient.len() {
        return Err(AdamWError::Shape);
    }
    let coefficients = Coefficients::new(step)?;

    // Validate through the last cell before storing any result. The mutable
    // page and shared gradient borrows keep the second pass's inputs stable.
    for (&cell, &grad) in page.iter().zip(gradient) {
        if ![cell.weight, cell.mean, cell.variance, grad]
            .into_iter()
            .all(f32::is_finite)
            || cell.variance < 0.0
            || !coefficients.evaluate(cell, grad).is_finite()
        {
            return Err(AdamWError::Arithmetic);
        }
    }

    // Each cell depends only on its own old value and gradient. The same
    // evaluation supplies the admitted next state without a scratch page.
    for (cell, &grad) in page.iter_mut().zip(gradient) {
        *cell = coefficients.evaluate(*cell, grad).next;
    }
    Ok(())
}

struct Coefficients {
    step: AdamWStep,
    mean_weight: f32,
    variance_weight: f32,
    mean_correction: f32,
    variance_correction: f32,
    decay: f32,
}

impl Coefficients {
    fn new(step: AdamWStep) -> Result<Self, AdamWError> {
        if ![
            step.learning_rate,
            step.weight_decay,
            step.epsilon,
            step.beta1,
            step.beta2,
            step.beta1_power,
            step.beta2_power,
        ]
        .into_iter()
        .all(f32::is_finite)
            || step.learning_rate < 0.0
            || step.weight_decay < 0.0
            || step.epsilon <= 0.0
            || !(0.0..1.0).contains(&step.beta1)
            || !(0.0..1.0).contains(&step.beta2)
            || !(0.0..=step.beta1).contains(&step.beta1_power)
            || !(0.0..=step.beta2).contains(&step.beta2_power)
        {
            return Err(AdamWError::Scalars);
        }
        let decay_amount = step.learning_rate * step.weight_decay;
        if !decay_amount.is_finite() || decay_amount > 1.0 {
            return Err(AdamWError::Scalars);
        }
        Ok(Self {
            step,
            mean_weight: 1.0 - step.beta1,
            variance_weight: 1.0 - step.beta2,
            mean_correction: 1.0 - step.beta1_power,
            variance_correction: 1.0 - step.beta2_power,
            decay: 1.0 - decay_amount,
        })
    }

    fn evaluate(&self, old: AdamWCell, gradient: f32) -> Evaluation {
        // Ordinary Rust f32 multiply and add each round separately. The
        // explicit f64 square root is the only widened production operation.
        let mean = (old.mean * self.step.beta1) + (gradient * self.mean_weight);
        let square = gradient * gradient;
        let variance = (old.variance * self.step.beta2) + (square * self.variance_weight);
        let mean_hat = mean / self.mean_correction;
        let variance_hat = variance / self.variance_correction;
        let deviation = f64::from(variance_hat).sqrt() as f32;
        let denominator = deviation + self.step.epsilon;
        let adjustment = mean_hat / denominator;
        let weight = (old.weight * self.decay) - (adjustment * self.step.learning_rate);

        Evaluation {
            next: AdamWCell {
                weight,
                mean,
                variance,
            },
            intermediate: [square, mean_hat, variance_hat, denominator, adjustment],
        }
    }
}

struct Evaluation {
    next: AdamWCell,
    intermediate: [f32; 5],
}

impl Evaluation {
    fn is_finite(&self) -> bool {
        // A corrected variance can overflow even if its uncorrected moment
        // and the weight update both appear finite.
        self.next.weight.is_finite()
            && self.next.mean.is_finite()
            && self.next.variance.is_finite()
            && self.intermediate.into_iter().all(f32::is_finite)
    }
}
