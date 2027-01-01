use neural_framework::adamw_page::{apply_adamw_page, AdamWCell, AdamWError, AdamWStep};

const STEP: AdamWStep = AdamWStep {
    learning_rate: 0.125,
    weight_decay: 0.5,
    epsilon: 1.0,
    beta1: 0.5,
    beta2: 0.75,
    beta1_power: 0.5,
    beta2_power: 0.75,
};

const INITIAL: AdamWCell = AdamWCell {
    weight: 2.0,
    mean: -0.0,
    variance: 0.0,
};

fn bits(cell: AdamWCell) -> [u32; 3] {
    [
        cell.weight.to_bits(),
        cell.mean.to_bits(),
        cell.variance.to_bits(),
    ]
}

#[test]
fn dyadic_step_and_explicit_bias_powers() {
    let mut page = [INITIAL];
    let gradient = [1.0_f32];
    assert_eq!(apply_adamw_page(&mut page, &gradient, STEP), Ok(()));
    assert_eq!(bits(page[0]), [0x3fe8_0000, 0x3f00_0000, 0x3e80_0000]);
    let later = AdamWStep {
        beta1_power: 0.25,
        beta2_power: 0.5625,
        ..STEP
    };
    let mut page = [INITIAL];
    apply_adamw_page(&mut page, &gradient, later).unwrap();
    assert_eq!(bits(page[0]), bits(wide_reference(INITIAL, 1.0, later)));
    assert_ne!(page[0].weight.to_bits(), 0x3fe8_0000);
    assert_eq!(gradient[0].to_bits(), 1.0f32.to_bits());
    assert_eq!(apply_adamw_page(&mut [], &[], later), Ok(()));
}

#[test]
fn admits_ieee_zero_and_preserves_separate_rounding() {
    let mut page = [AdamWCell {
        weight: -0.0,
        mean: f32::from_bits(0x3f80_0001),
        variance: -0.0,
    }];
    let step = AdamWStep {
        learning_rate: -0.0,
        weight_decay: -0.0,
        beta1: 0.75,
        beta1_power: 0.75,
        ..STEP
    };
    let gradient = f32::from_bits(0xc040_0002);
    apply_adamw_page(&mut page, &[gradient], step).unwrap();
    let fused = f32::from_bits(0x3f80_0001).mul_add(0.75, gradient * 0.25);
    assert_eq!(fused.to_bits(), 0xb300_0000);
    assert_eq!(page[0].mean.to_bits(), 0);
    assert_eq!(
        bits(page[0]),
        bits(wide_reference(
            AdamWCell {
                weight: -0.0,
                mean: f32::from_bits(0x3f80_0001),
                variance: -0.0,
            },
            gradient,
            step
        ))
    );
}

#[test]
fn shape_and_scalar_refusals_precede_cell_admission() {
    let nonfinite = f32::from_bits(0x7fc0_0121);
    let original = AdamWCell {
        weight: nonfinite,
        ..INITIAL
    };
    let invalid = [
        AdamWStep {
            learning_rate: -1.0,
            ..STEP
        },
        AdamWStep {
            weight_decay: -1.0,
            ..STEP
        },
        AdamWStep {
            epsilon: 0.0,
            ..STEP
        },
        AdamWStep {
            epsilon: f32::INFINITY,
            ..STEP
        },
        AdamWStep { beta1: 1.0, ..STEP },
        AdamWStep {
            beta2: -0.5,
            ..STEP
        },
        AdamWStep {
            beta1_power: -0.25,
            ..STEP
        },
        AdamWStep {
            beta2_power: 0.875,
            ..STEP
        },
        AdamWStep {
            learning_rate: f32::MAX,
            weight_decay: 2.0,
            ..STEP
        },
        AdamWStep {
            learning_rate: 1.0,
            weight_decay: 2.0,
            ..STEP
        },
    ];
    for step in invalid {
        let mut page = [original];
        assert_eq!(
            apply_adamw_page(&mut page, &[], step),
            Err(AdamWError::Shape)
        );
        assert_eq!(
            apply_adamw_page(&mut page, &[0.0], step),
            Err(AdamWError::Scalars)
        );
        assert_eq!(
            apply_adamw_page(&mut [], &[], step),
            Err(AdamWError::Scalars)
        );
        assert_eq!(bits(page[0]), bits(original));
    }
}

#[test]
fn rejects_a_late_cell_without_changing_any_page_word() {
    let large_beta = f32::from_bits(0x3f7f_ffff);
    let nan = f32::from_bits(0x7fc0_0121);
    let bad = [
        (
            AdamWCell {
                weight: nan,
                ..INITIAL
            },
            0.0,
            STEP,
        ),
        (
            AdamWCell {
                mean: f32::NEG_INFINITY,
                ..INITIAL
            },
            0.0,
            STEP,
        ),
        (
            AdamWCell {
                variance: f32::INFINITY,
                ..INITIAL
            },
            0.0,
            STEP,
        ),
        (
            AdamWCell {
                variance: -1.0,
                ..INITIAL
            },
            0.0,
            STEP,
        ),
        (INITIAL, nan, STEP),
        (INITIAL, f32::MAX, STEP),
        // The corrected variance overflows even though the uncorrected
        // moments and the apparent final weight are finite.
        (
            AdamWCell {
                variance: f32::MAX,
                ..INITIAL
            },
            0.0,
            AdamWStep {
                beta2: large_beta,
                beta2_power: large_beta,
                ..STEP
            },
        ),
        (
            AdamWCell {
                mean: f32::MAX,
                ..INITIAL
            },
            0.0,
            AdamWStep {
                beta1: large_beta,
                beta1_power: large_beta,
                ..STEP
            },
        ),
        (
            AdamWCell {
                weight: f32::MAX,
                ..INITIAL
            },
            -1.0,
            AdamWStep {
                learning_rate: f32::MAX,
                weight_decay: 0.0,
                ..STEP
            },
        ),
        (
            AdamWCell {
                mean: 1.0,
                ..INITIAL
            },
            0.0,
            AdamWStep {
                epsilon: f32::from_bits(1),
                ..STEP
            },
        ),
    ];
    for (last, grad, step) in bad {
        let mut page = [INITIAL, INITIAL, last];
        let before = page.map(bits);
        assert_eq!(
            apply_adamw_page(&mut page, &[0.0, 0.0, grad], step),
            Err(AdamWError::Arithmetic)
        );
        assert_eq!(page.map(bits), before);
    }
}

fn wide_reference(old: AdamWCell, g: f32, s: AdamWStep) -> AdamWCell {
    // Widen individual operations to model their separate float32
    // roundings. Generated operands are finite and bounded.
    let m = |a: f32, b: f32| (f64::from(a) * f64::from(b)) as f32;
    let a = |a: f32, b: f32| (f64::from(a) + f64::from(b)) as f32;
    let d = |a: f32, b: f32| (f64::from(a) / f64::from(b)) as f32;
    let complement = |v: f32| (1.0 - f64::from(v)) as f32;
    let mean = a(m(old.mean, s.beta1), m(g, complement(s.beta1)));
    let variance = a(m(old.variance, s.beta2), m(m(g, g), complement(s.beta2)));
    let rms = f64::from(d(variance, complement(s.beta2_power))).sqrt() as f32;
    let adjustment = m(
        s.learning_rate,
        d(d(mean, complement(s.beta1_power)), a(rms, s.epsilon)),
    );
    AdamWCell {
        weight: a(
            m(old.weight, complement(m(s.learning_rate, s.weight_decay))),
            -adjustment,
        ),
        mean,
        variance,
    }
}

#[test]
fn bounded_oracle_and_partition_law() {
    let mut seed = 0x1234_5678_91ab_cdef_u64;
    let mut word = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 52) as f32 / 4096.0
    };
    for trial in 0..512 {
        let mut old = [INITIAL; 17];
        let mut gradient = [0.0; 17];
        for (cell, grad) in old.iter_mut().zip(&mut gradient) {
            *cell = AdamWCell {
                weight: word() - 0.5,
                mean: word() - 0.5,
                variance: word(),
            };
            *grad = word() - 0.5;
        }
        let beta1 = word();
        let beta2 = word();
        let step = AdamWStep {
            learning_rate: word(),
            weight_decay: word(),
            epsilon: word() + 0.001,
            beta1,
            beta2,
            beta1_power: beta1 * word(),
            beta2_power: beta2 * word(),
        };
        let expected =
            std::array::from_fn::<_, 17, _>(|i| bits(wide_reference(old[i], gradient[i], step)));
        let mut whole = old;
        apply_adamw_page(&mut whole, &gradient, step).unwrap();
        assert_eq!(whole.map(bits), expected, "whole page {trial}");
        let pivot = trial % 18;
        let (a, b) = old.split_at_mut(pivot);
        let (ga, gb) = gradient.split_at(pivot);
        apply_adamw_page(a, ga, step).unwrap();
        apply_adamw_page(b, gb, step).unwrap();
        assert_eq!(old.map(bits), expected, "split page {trial}");
    }
}

#[test]
fn typed_errors_have_distinct_static_diagnostics() {
    let errors = [
        (AdamWError::Shape, "AdamW page and gradient lengths differ"),
        (
            AdamWError::Scalars,
            "AdamW step scalars are outside the admitted domain",
        ),
        (
            AdamWError::Arithmetic,
            "AdamW page has invalid input or arithmetic",
        ),
    ];
    for (error, expected) in errors {
        let reported: &dyn std::error::Error = &error;
        assert_eq!(reported.to_string(), expected);
        assert!(reported.source().is_none());
    }
}
