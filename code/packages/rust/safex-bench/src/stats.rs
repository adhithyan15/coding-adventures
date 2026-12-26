//! The statistics the reports use, and nothing more.
//!
//! - **Median with a 95% interval.** From the order statistics: with `n`
//!   samples, the number below the true median is Binomial(n, 1/2), so
//!   `[x(r), x(n-r+1)]` covers the median with probability
//!   `1 - 2 P(B < r)`. No shape is assumed for the timings, which are skewed.
//!   Below 6 samples no interval reaches 95%, and none is given.
//! - **Proportion with a 95% interval.** Wilson's, which behaves at 0 and 1.
//! - **Median of ratios** across patterns: a percentile bootstrap with a fixed
//!   seed, so a report can be made again from the same numbers. One pattern
//!   gives several rows that move together, so whole patterns are resampled
//!   (a **cluster bootstrap**); resampling rows would claim too much.

/// A median and, when there are enough samples, its 95% interval.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
    pub n: usize,
    pub median: f64,
    pub ci: Option<(f64, f64)>,
}

fn middle(sorted: &[f64]) -> f64 {
    let n = sorted.len();
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    }
}

/// The largest rank `r` (from 1) with `P(Binomial(n, 1/2) < r) <= 0.025`, or
/// `None` if even `r = 1` is too wide.
pub fn interval_rank(n: usize) -> Option<usize> {
    // Terms in log space: 0.5^n underflows for large n.
    let mut log_term = n as f64 * 0.5_f64.ln();
    let mut below = 0.0;
    let mut rank = 0;
    for k in 0..n / 2 {
        below += log_term.exp();
        if below > 0.025 {
            break;
        }
        rank = k + 1;
        log_term += ((n - k) as f64 / (k + 1) as f64).ln();
    }
    (rank > 0).then_some(rank)
}

/// Median and interval of `samples`, or `None` if there are none.
pub fn summarise(samples: &[f64]) -> Option<Summary> {
    if samples.is_empty() {
        return None;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    Some(Summary {
        n,
        median: middle(&sorted),
        ci: interval_rank(n).map(|r| (sorted[r - 1], sorted[n - r])),
    })
}

/// Wilson's 95% interval for `hits` out of `n`.
pub fn wilson(hits: usize, n: usize) -> Option<(f64, f64)> {
    if n == 0 || hits > n {
        return None;
    }
    let z = 1.959_963_985_f64;
    let n = n as f64;
    let p = hits as f64 / n;
    let denominator = 1.0 + z * z / n;
    let centre = (p + z * z / (2.0 * n)) / denominator;
    let half = z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt() / denominator;
    Some(((centre - half).max(0.0), (centre + half).min(1.0)))
}

/// The median of `values` with a bootstrap 95% interval.
pub fn bootstrap_median(values: &[f64], rounds: usize) -> Option<Summary> {
    let mut summary = summarise(values)?;
    if values.len() < 6 || rounds < 100 {
        summary.ci = None;
        return Some(summary);
    }
    let mut rng = crate::inputs::Rng::new(0x5AFE_BE7C);
    let mut medians: Vec<f64> = (0..rounds)
        .map(|_| {
            let mut draw: Vec<f64> = (0..values.len())
                .map(|_| values[rng.below(values.len())])
                .collect();
            draw.sort_by(f64::total_cmp);
            middle(&draw)
        })
        .collect();
    medians.sort_by(f64::total_cmp);
    summary.ci = Some((medians[rounds / 40], medians[rounds - 1 - rounds / 40]));
    Some(summary)
}

/// The median of all the values in `clusters`, with a 95% interval from
/// resampling whole clusters with replacement. `n` is the number of values.
/// There is no interval for fewer than 6 non-empty clusters.
pub fn cluster_bootstrap_median(clusters: &[Vec<f64>], rounds: usize) -> Option<Summary> {
    let clusters: Vec<&Vec<f64>> = clusters.iter().filter(|c| !c.is_empty()).collect();
    let all: Vec<f64> = clusters.iter().flat_map(|c| c.iter().copied()).collect();
    let mut summary = summarise(&all)?;
    summary.ci = None;
    if clusters.len() < 6 || rounds < 100 {
        return Some(summary);
    }
    let mut rng = crate::inputs::Rng::new(0x5AFE_BE7C);
    let mut medians: Vec<f64> = (0..rounds)
        .map(|_| {
            let mut draw: Vec<f64> = (0..clusters.len())
                .flat_map(|_| clusters[rng.below(clusters.len())].iter().copied())
                .collect();
            draw.sort_by(f64::total_cmp);
            middle(&draw)
        })
        .collect();
    medians.sort_by(f64::total_cmp);
    summary.ci = Some((medians[rounds / 40], medians[rounds - 1 - rounds / 40]));
    Some(summary)
}

/// The slope of `log(y)` on `log(x)` by least squares: about 1 for linear
/// growth, 2 for quadratic.
pub fn growth_exponent(points: &[(f64, f64)]) -> Option<f64> {
    if points.len() < 2 || points.iter().any(|&(x, y)| x <= 0.0 || y <= 0.0) {
        return None;
    }
    let logs: Vec<(f64, f64)> = points.iter().map(|&(x, y)| (x.ln(), y.ln())).collect();
    let n = logs.len() as f64;
    let mx = logs.iter().map(|p| p.0).sum::<f64>() / n;
    let my = logs.iter().map(|p| p.1).sum::<f64>() / n;
    let sxx = logs.iter().map(|p| (p.0 - mx).powi(2)).sum::<f64>();
    let sxy = logs.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>();
    (sxx > 0.0).then(|| sxy / sxx)
}
