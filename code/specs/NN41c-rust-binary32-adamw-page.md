# NN41c: Binary32 AdamW page updates for Rust

Rust applications can apply the same AdamW update to each caller-owned page.
The arithmetic follows the NN41b Go contract. The application advances both
binary32 beta powers once per global optimizer step and supplies those powers
to each page update.

## Rust interface

The API lives in `neural_framework::adamw_page`.

```rust
pub struct AdamWCell {
    pub weight: f32,
    pub mean: f32,
    pub variance: f32,
}

pub struct AdamWStep {
    pub learning_rate: f32,
    pub weight_decay: f32,
    pub epsilon: f32,
    pub beta1: f32,
    pub beta2: f32,
    pub beta1_power: f32,
    pub beta2_power: f32,
}

pub enum AdamWError {
    Shape,
    Scalars,
    Arithmetic,
}

pub fn apply_adamw_page(
    page: &mut [AdamWCell],
    gradient: &[f32],
    step: AdamWStep,
) -> Result<(), AdamWError>;
```

A cell holds one weight and its uncorrected first and second moments. Gradient
indices match cell indices. The writer borrows the page exclusively and the
gradient for reading.

## Admission and publication

1. Unequal slice lengths return `Shape`.
2. Scalars must be finite. Rate and decay are nonnegative, epsilon is
   positive, each beta is in `[0, 1)`, and each already-advanced power is in
   `[0, beta]` for its beta. The rate-decay product must round to a finite
   binary32 number at most one. An invalid step returns `Scalars`.
3. Each weight, mean, variance and gradient must be finite, and each
   variance must be nonnegative. All listed intermediates must be finite.
   An invalid cell or intermediate returns `Arithmetic`.

Equal empty slices admit a valid step. Ordinary IEEE comparisons admit
negative zero where nonnegative values are permitted. On refusal the writer
leaves every word untouched, including signed zeros. The gradient is read-only.

The writer performs a read-only validation pass, then recomputes the same
candidate for each cell and writes it in place. It uses linear time and
constant extra space without allocating a scratch page or acquiring host
authority. Cursor advancement, storage and transactions across pages belong
to the caller. Updating adjacent slices of an admitted page with the same
step produces the same words as updating their concatenation.

## Arithmetic

`f32` denotes a separate rounding to binary32, including the two terms of
each addition or subtraction. The square root takes the exact binary64
widening of the corrected variance and rounds its result back to binary32.

```text
a1 = f32(1 - beta1)
a2 = f32(1 - beta2)
c1 = f32(1 - beta1_power)
c2 = f32(1 - beta2_power)
decay = f32(1 - f32(learning_rate * weight_decay))

mean = f32(f32(old.mean * beta1) + f32(gradient * a1))
square = f32(gradient * gradient)
variance = f32(f32(old.variance * beta2) + f32(square * a2))
mean_hat = f32(mean / c1)
variance_hat = f32(variance / c2)
deviation = f32(sqrt(f64(variance_hat)))
denominator = f32(deviation + epsilon)
adjustment = f32(mean_hat / denominator)
weight = f32(f32(old.weight * decay) - f32(adjustment * learning_rate))
```

The new cell contains `weight`, `mean`, and `variance`.
