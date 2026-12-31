//! Lower a bounded diagonal state-space transition to an ordinary MatrixIR graph.

use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, TensorId};
use std::fmt;

/// Number of independent sequence lanes in the portable chunk profile.
pub const BATCH_ROWS: usize = 8;
const MAX_DECAY: f32 = 0.875;
const INPUT_GAIN: f32 = 0.125;
const MAX_READOUT: f32 = 16.0;

/// Supported numbers of chronological samples per graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagonalSsmChunk {
    /// One chronological sample.
    One = 1,
    /// Four chronological samples.
    Four = 4,
    /// Eight chronological samples.
    Eight = 8,
}

impl DiagonalSsmChunk {
    /// Number of sample inputs following the initial carry.
    pub const fn steps(self) -> usize {
        self as usize
    }
}

/// Immutable F32 recurrence and readout coefficients admitted by the profile.
#[derive(Clone, Debug, PartialEq)]
pub struct DiagonalSsmParameters {
    decay: Vec<f32>,
    readout: Vec<f32>,
    bias: f32,
}

impl DiagonalSsmParameters {
    /// Copy validated coefficients with one to three channels and a scalar bias.
    ///
    /// Decays must be finite in `[-0.875, 0.875]`. Each readout coefficient
    /// and the bias must be finite in `[-16, 16]`.
    pub fn new(decay: &[f32], readout: &[f32], bias: f32) -> Result<Self, DiagonalSsmError> {
        if !(1..=3).contains(&decay.len()) || decay.len() != readout.len() {
            return Err(DiagonalSsmError::CoefficientWidth);
        }
        if !bounded(decay, MAX_DECAY) {
            return Err(DiagonalSsmError::DecayOutsideProfile);
        }
        if !bounded(readout, MAX_READOUT) || !bounded(&[bias], MAX_READOUT) {
            return Err(DiagonalSsmError::ReadoutOutsideProfile);
        }
        Ok(Self {
            decay: decay.to_vec(),
            readout: readout.to_vec(),
            bias,
        })
    }

    /// Number of channels in each lane of an input or carry tensor.
    pub fn width(&self) -> usize {
        self.decay.len()
    }

    /// Check and encode a single `[8, width]` carry or sample binding.
    ///
    /// The inputs are flattened in row-major order. Graph consumers that
    /// bypass this encoder enforce the same finite `[-1, 1]` value domain.
    pub fn encode_rows(&self, values: &[f32]) -> Result<Vec<u8>, DiagonalSsmError> {
        if values.len() != BATCH_ROWS * self.width() {
            return Err(DiagonalSsmError::BindingLength);
        }
        if !bounded(values, 1.0) {
            return Err(DiagonalSsmError::BindingOutsideProfile);
        }
        Ok(encode(values.iter().copied()))
    }
}

/// The fixed graph and its carry, sample, and prediction tensor IDs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagonalSsmGraph {
    /// A MatrixIR graph with owned coefficient constants.
    pub graph: Graph,
    /// F32 `[8, width]` initial carry and first graph input.
    pub initial_carry: TensorId,
    /// F32 `[8, width]` sample tensor IDs in chronological binding order.
    pub samples: Vec<TensorId>,
    /// F32 `[8, width]` next carry and first graph output.
    pub final_carry: TensorId,
    /// F32 `[8, 1]` scalar readout per lane and second graph output.
    pub prediction: TensorId,
}

/// The attempted admission or the lowered graph violated a constraint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiagonalSsmError {
    /// The decay and readout widths must agree and be between one and three.
    CoefficientWidth,
    /// A decay is outside the finite profile.
    DecayOutsideProfile,
    /// A readout coefficient or bias is outside the finite profile.
    ReadoutOutsideProfile,
    /// The carry or sample slice has an incorrect length for its width.
    BindingLength,
    /// The carry or sample data is outside the finite profile.
    BindingOutsideProfile,
    /// MatrixIR rejected the lowered graph.
    InvalidGraph(IrError),
}

impl fmt::Display for DiagonalSsmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let detail = match self {
            Self::CoefficientWidth => {
                "decay and readout widths must agree and be between one and three"
            }
            Self::DecayOutsideProfile => "decays must be finite and in [-0.875, 0.875]",
            Self::ReadoutOutsideProfile => {
                "readout coefficients and bias must be finite and in [-16, 16]"
            }
            Self::BindingLength => "carry or sample must have eight rows of the configured width",
            Self::BindingOutsideProfile => "carry and samples must be finite and in [-1, 1]",
            Self::InvalidGraph(error) => {
                return write!(f, "invalid diagonal state-space MatrixIR graph: {error:?}")
            }
        };
        f.write_str(detail)
    }
}

impl std::error::Error for DiagonalSsmError {}

/// Lower one chunk using separate multiplies and addition for each state step.
///
/// Each lane computes `carry = decay * carry + 0.125 * input` per channel.
/// The product bounds of 0.875 and 0.125 give a closed `[-1, 1]` carry
/// domain. The same carry can be passed into the next graph, regardless of the
/// partition used. The final affine readout is separate from the carry update.
pub fn build_diagonal_ssm_graph(
    parameters: &DiagonalSsmParameters,
    chunk: DiagonalSsmChunk,
) -> Result<DiagonalSsmGraph, DiagonalSsmError> {
    let batch = BATCH_ROWS as u32;
    let width = parameters.width() as u32;
    let state_shape = Shape::from(&[batch, width]);
    let mut builder = GraphBuilder::new();
    let initial = builder.input(DType::F32, state_shape.clone());
    let samples: Vec<_> = (0..chunk.steps())
        .map(|_| builder.input(DType::F32, state_shape.clone()))
        .collect();
    let decay = builder.constant(
        DType::F32,
        state_shape.clone(),
        encode(
            parameters
                .decay
                .iter()
                .copied()
                .cycle()
                .take(BATCH_ROWS * parameters.width()),
        ),
    );
    let scale = builder.constant(
        DType::F32,
        state_shape,
        encode(std::iter::repeat_n(
            INPUT_GAIN,
            BATCH_ROWS * parameters.width(),
        )),
    );
    let readout = builder.constant(
        DType::F32,
        Shape::from(&[width, 1]),
        encode(parameters.readout.iter().copied()),
    );
    let bias = builder.constant(
        DType::F32,
        Shape::from(&[batch, 1]),
        encode([parameters.bias; BATCH_ROWS]),
    );
    let mut carry = initial.clone();
    for sample in &samples {
        let memory = builder.mul(&carry, &decay);
        let drive = builder.mul(sample, &scale);
        carry = builder.add(&memory, &drive);
    }
    let projection = builder.matmul(&carry, &readout);
    let prediction = builder.add(&projection, &bias);
    builder.output(&carry);
    builder.output(&prediction);
    Ok(DiagonalSsmGraph {
        graph: builder.build().map_err(DiagonalSsmError::InvalidGraph)?,
        initial_carry: initial.id,
        samples: samples.into_iter().map(|sample| sample.id).collect(),
        final_carry: carry.id,
        prediction: prediction.id,
    })
}

fn bounded(values: &[f32], limit: f32) -> bool {
    values.iter().all(|value| (-limit..=limit).contains(value))
}

fn encode(values: impl IntoIterator<Item = f32>) -> Vec<u8> {
    values.into_iter().flat_map(f32::to_le_bytes).collect()
}
