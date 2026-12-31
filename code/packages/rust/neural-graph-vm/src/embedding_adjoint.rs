//! F32 token and positional embedding adjoints for a bounded sequence batch.

use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, TensorId};
use std::fmt;

const MAX_FEATURE_ADJOINT: f32 = 64.0;
const F32_BYTES: usize = std::mem::size_of::<f32>();

/// Extents shared by the graph builder and the input encoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmbeddingAdjointShape {
    batch: u32,
    steps: u32,
    vocabulary: u32,
    width: u32,
}

impl EmbeddingAdjointShape {
    /// Check the portable CPU and Metal profile.
    ///
    /// Batches have 1–8 examples of 1–3 tokens, vocabulary size 1–8, and
    /// feature width 1–4.
    pub fn new(
        batch: u32,
        steps: u32,
        vocabulary: u32,
        width: u32,
    ) -> Result<Self, EmbeddingAdjointError> {
        if !(1..=8).contains(&batch)
            || !(1..=3).contains(&steps)
            || !(1..=8).contains(&vocabulary)
            || !(1..=4).contains(&width)
        {
            return Err(EmbeddingAdjointError::ShapeOutsidePortableProfile);
        }
        Ok(Self {
            batch,
            steps,
            vocabulary,
            width,
        })
    }

    fn rows(self) -> u32 {
        self.batch * self.steps
    }
}

/// MatrixIR program and explicit input and output tensor IDs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbeddingAdjointGraph {
    /// Constant-free graph with a transpose, matrix product, and reshape.
    pub graph: Graph,
    /// F32 `[batch * steps, vocabulary]` one-hot input.
    pub token_one_hot: TensorId,
    /// F32 `[batch * steps, width]` upstream input.
    pub feature_adjoints: TensorId,
    /// F32 `[vocabulary, width]` sum of contributions by token ID.
    pub token_adjoints: TensorId,
    /// F32 `[batch, steps, width]` direct position contributions.
    pub position_adjoints: TensorId,
}

/// An input, output, or graph validation failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmbeddingAdjointError {
    /// One or more extents exceed the portable profile.
    ShapeOutsidePortableProfile,
    /// One token ID is required per chronological row.
    TokenCount,
    /// One upstream gradient per chronological row and feature is required.
    FeatureCount,
    /// A token ID is outside the vocabulary.
    TokenOutOfRange,
    /// An upstream feature is outside the finite domain `[-64, 64]`.
    FeatureOutOfRange,
    /// An output byte count differs from its declared tensor size.
    OutputLength,
    /// A returned token gradient exceeds the finite sum bound.
    TokenAdjointOutOfRange,
    /// A positional readback differs from its original feature gradient bytes.
    PositionAdjointMismatch,
    /// MatrixIR rejected the constructed graph.
    InvalidGraph(IrError),
}

impl fmt::Display for EmbeddingAdjointError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        let description = match self {
            Self::ShapeOutsidePortableProfile => {
                "embedding adjoint shape exceeds the portable profile"
            }
            Self::TokenCount => "embedding adjoint expects one token ID per row",
            Self::FeatureCount => {
                "embedding adjoint expects one upstream gradient per row and feature"
            }
            Self::TokenOutOfRange => "embedding token ID exceeds the vocabulary",
            Self::FeatureOutOfRange => {
                "embedding upstream features must be finite and in [-64, 64]"
            }
            Self::OutputLength => "embedding adjoint output length differs from its binding",
            Self::TokenAdjointOutOfRange => "embedding token output exceeds its finite sum bound",
            Self::PositionAdjointMismatch => {
                "embedding position output differs from the upstream bytes"
            }
            Self::InvalidGraph(error) => {
                return write!(
                    output,
                    "invalid embedding adjoint MatrixIR graph: {error:?}"
                )
            }
        };
        output.write_str(description)
    }
}

impl std::error::Error for EmbeddingAdjointError {}

/// Build the embedding adjoint for a shape shared with the input encoder.
///
/// With a one-hot input `H` and feature adjoints `G`, the token gradient is
/// `Hᵀ × G`. Each occurrence of a token contributes at its own row. The
/// derivative of a positional addition is the direct upstream word.
pub fn build_embedding_adjoint_graph(
    shape: EmbeddingAdjointShape,
) -> Result<EmbeddingAdjointGraph, EmbeddingAdjointError> {
    let mut builder = GraphBuilder::new();
    let one_hot = builder.input(DType::F32, Shape::from(&[shape.rows(), shape.vocabulary]));
    let upstream = builder.input(DType::F32, Shape::from(&[shape.rows(), shape.width]));
    let transpose = builder.transpose(&one_hot, vec![1, 0]);
    let token = builder.matmul(&transpose, &upstream);
    let position = builder.reshape(
        &upstream,
        Shape::from(&[shape.batch, shape.steps, shape.width]),
    );
    builder.output(&token);
    builder.output(&position);
    Ok(EmbeddingAdjointGraph {
        graph: builder
            .build()
            .map_err(EmbeddingAdjointError::InvalidGraph)?,
        token_one_hot: one_hot.id,
        feature_adjoints: upstream.id,
        token_adjoints: token.id,
        position_adjoints: position.id,
    })
}

/// Validated bindings retained as the reference for positional readback.
#[derive(Debug, PartialEq, Eq)]
pub struct EmbeddingAdjointInputs {
    shape: EmbeddingAdjointShape,
    one_hot: Vec<u8>,
    upstream: Vec<u8>,
}

/// Both validated output tensors in row-major order.
#[derive(Debug, PartialEq)]
pub struct EmbeddingAdjoints {
    /// One accumulated row per token ID.
    pub token: Vec<f32>,
    /// One upstream row per position of every example.
    pub position: Vec<f32>,
}

/// Check flat example-major inputs and encode the little-endian graph bindings.
pub fn encode_embedding_adjoint_inputs(
    shape: EmbeddingAdjointShape,
    ids: &[u32],
    upstream: &[f32],
) -> Result<EmbeddingAdjointInputs, EmbeddingAdjointError> {
    if ids.len() != shape.rows() as usize {
        return Err(EmbeddingAdjointError::TokenCount);
    }
    if upstream.len() != (shape.rows() * shape.width) as usize {
        return Err(EmbeddingAdjointError::FeatureCount);
    }
    if ids.iter().any(|&id| id >= shape.vocabulary) {
        return Err(EmbeddingAdjointError::TokenOutOfRange);
    }
    if upstream
        .iter()
        .any(|value| !(-MAX_FEATURE_ADJOINT..=MAX_FEATURE_ADJOINT).contains(value))
    {
        return Err(EmbeddingAdjointError::FeatureOutOfRange);
    }
    let one_hot = ids
        .iter()
        .flat_map(|&id| (0..shape.vocabulary).map(move |column| f32::from(u8::from(column == id))))
        .flat_map(f32::to_le_bytes)
        .collect();
    let upstream = upstream
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    Ok(EmbeddingAdjointInputs {
        shape,
        one_hot,
        upstream,
    })
}

impl EmbeddingAdjointInputs {
    /// Borrow the one-hot and feature buffers in graph input order.
    pub fn input_bytes(&self) -> [&[u8]; 2] {
        [&self.one_hot, &self.upstream]
    }

    /// Admit both completed readbacks together, in graph output order.
    pub fn decode_outputs(
        &self,
        [token, position]: [&[u8]; 2],
    ) -> Result<EmbeddingAdjoints, EmbeddingAdjointError> {
        let token_bytes = (self.shape.vocabulary * self.shape.width) as usize * F32_BYTES;
        if token.len() != token_bytes || position.len() != self.upstream.len() {
            return Err(EmbeddingAdjointError::OutputLength);
        }
        if position != self.upstream {
            return Err(EmbeddingAdjointError::PositionAdjointMismatch);
        }
        let max_token_adjoint = self.shape.rows() as f32 * MAX_FEATURE_ADJOINT;
        let token: Vec<_> = token
            .as_chunks::<F32_BYTES>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect();
        if token
            .iter()
            .any(|value| !(-max_token_adjoint..=max_token_adjoint).contains(value))
        {
            return Err(EmbeddingAdjointError::TokenAdjointOutOfRange);
        }
        let position = position
            .as_chunks::<F32_BYTES>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect();
        Ok(EmbeddingAdjoints { token, position })
    }
}
