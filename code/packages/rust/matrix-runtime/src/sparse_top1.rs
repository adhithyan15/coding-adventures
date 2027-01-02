//! Host top-1 dispatch roster from finite row-major router logits.

use std::{collections::BTreeMap, fmt};

/// The selected expert for every row and the groups for active experts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Top1Routing {
    row_to_expert: Vec<usize>,
    groups: Vec<ExpertRows>,
}

impl Top1Routing {
    /// Expert indices in original row order.
    pub fn row_to_expert(&self) -> &[usize] {
        &self.row_to_expert
    }

    /// Groups ordered by ascending expert index.
    pub fn groups(&self) -> &[ExpertRows] {
        &self.groups
    }
}

/// The rows assigned to an expert with at least one selected row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpertRows {
    expert_id: usize,
    rows: Vec<usize>,
}

impl ExpertRows {
    /// The expert's zero-based index in each score row.
    pub fn expert_id(&self) -> usize {
        self.expert_id
    }

    /// Original zero-based row indices in ascending order.
    pub fn rows(&self) -> &[usize] {
        &self.rows
    }
}

/// A shape or score that prevents construction of a complete roster.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Top1RoutingError {
    /// An input row cannot select an expert from an empty expert dimension.
    ZeroExperts,
    /// The shape's score count does not fit in `usize`.
    ScoreCountOverflow { rows: usize, experts: usize },
    /// The score slice has a different length from the shape's score count.
    ScoreCountMismatch { expected: usize, actual: usize },
    /// The first nonfinite score in row-major order.
    NonFiniteScore { row: usize, expert: usize },
}

impl fmt::Display for Top1RoutingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroExperts => f.write_str("top-1 routing requires a positive expert count"),
            Self::ScoreCountOverflow { rows, experts } => {
                write!(
                    f,
                    "score count overflows for {rows} rows and {experts} experts"
                )
            }
            Self::ScoreCountMismatch { expected, actual } => {
                write!(f, "expected {expected} scores, received {actual}")
            }
            Self::NonFiniteScore { row, expert } => {
                write!(f, "nonfinite score at row {row}, expert {expert}")
            }
        }
    }
}

impl std::error::Error for Top1RoutingError {}

/// Plan one expert assignment per row of dense F32 router logits.
///
/// A positive expert dimension is required. A zero-row batch with no scores
/// produces an empty roster. The earliest maximum wins each row, including
/// ties between positive and negative zero. Shape errors are reported
/// before any score is read, and a nonfinite score rejects the entire batch.
///
/// This scans the caller's logits once and stores one assignment and one
/// grouped row index per row, with an entry only for each active expert.
pub fn plan_top1(
    logits: &[f32],
    rows: usize,
    expert_count: usize,
) -> Result<Top1Routing, Top1RoutingError> {
    if expert_count == 0 {
        return Err(Top1RoutingError::ZeroExperts);
    }
    let expected = rows
        .checked_mul(expert_count)
        .ok_or(Top1RoutingError::ScoreCountOverflow {
            rows,
            experts: expert_count,
        })?;
    if logits.len() != expected {
        return Err(Top1RoutingError::ScoreCountMismatch {
            expected,
            actual: logits.len(),
        });
    }

    let mut row_to_expert = Vec::with_capacity(rows);
    let mut rows_by_expert = BTreeMap::<usize, Vec<usize>>::new();

    for (row, scores) in logits.chunks_exact(expert_count).enumerate() {
        let mut winner = 0;
        let mut highest = f32::NEG_INFINITY;
        for (expert, &score) in scores.iter().enumerate() {
            if !score.is_finite() {
                return Err(Top1RoutingError::NonFiniteScore { row, expert });
            }
            // The first finite score exceeds the sentinel. A strict update
            // keeps the earlier index for every subsequent equal score.
            if score > highest {
                highest = score;
                winner = expert;
            }
        }
        row_to_expert.push(winner);
        rows_by_expert.entry(winner).or_default().push(row);
    }

    // BTreeMap iteration establishes expert order without a dense table.
    let groups = rows_by_expert
        .into_iter()
        .map(|(expert_id, rows)| ExpertRows { expert_id, rows })
        .collect();
    Ok(Top1Routing {
        row_to_expert,
        groups,
    })
}
