//! Compile validated dense layers directly to native F32 MatrixIR.

use std::fmt;

use matrix_ir::{DType, Graph, GraphBuilder, Shape, TensorId};

use crate::{Activation, DenseLayer, DenseNetwork};

const MAX_ROWS: u32 = 16_384;
const MAX_WIDTH: usize = 16_384;
const MAX_LAYERS: usize = 64;
const MAX_TENSOR_ELEMENTS: u64 = 4_194_304;
const MAX_GRAPH_ELEMENTS: u64 = 8_388_608;

/// A validated F32 forward graph and its input/output bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DenseMatrixForward {
    pub graph: Graph,
    pub input: TensorId,
    pub output: TensorId,
    pub checkpoint_step: u64,
}

/// Refusals from the bounded native F32 adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DenseMatrixError {
    BatchRows,
    TensorBudget,
    UnsupportedActivation,
    NonFiniteF32,
    InvalidGraph,
}

impl fmt::Display for DenseMatrixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "dense MatrixIR lowering {:?}", self)
    }
}

impl std::error::Error for DenseMatrixError {}

impl DenseNetwork {
    /// Lower a validated dense model directly to MatrixIR forward operations.
    ///
    /// Input and output are F32 row-major matrices with the given batch size.
    /// Weights and biases are finite F32 copies. The model's F64 parameters
    /// and checkpoint step are preserved, and the caller owns execution.
    pub fn lower_forward_to_matrix_ir(
        &self,
        batch_rows: u32,
    ) -> Result<DenseMatrixForward, DenseMatrixError> {
        validate_budget(&self.layers, batch_rows)?;
        let mut builder = GraphBuilder::new();
        let input_width = self.layers[0].weights.len() as u32;
        let mut current = builder.input(DType::F32, Shape::from(&[batch_rows, input_width]));
        let input = current.id;

        for layer in &self.layers {
            let fan_in = layer.weights.len() as u32;
            let fan_out = layer.biases.len() as u32;
            let weight_bytes =
                encode_f32(layer.weights.iter().flatten(), (fan_in * fan_out) as usize)?;
            let bias_bytes = encode_f32(layer.biases.iter(), fan_out as usize)?;
            let weights =
                builder.constant(DType::F32, Shape::from(&[fan_in, fan_out]), weight_bytes);
            let bias = builder.constant(DType::F32, Shape::from(&[1, fan_out]), bias_bytes);

            // Reduce products first, then add the bias for each output column
            // as in NN37. The bias row is independent of the sample index.
            let product = builder.matmul(&current, &weights);
            let bias_batch = if batch_rows == 1 {
                bias
            } else {
                builder.broadcast(&bias, product.shape.clone())
            };
            let affine = builder.add(&product, &bias_batch);
            current = if layer.activation == Activation::Tanh {
                builder.tanh(&affine)
            } else {
                affine
            };
        }
        builder.output(&current);
        let graph = builder
            .build()
            .map_err(|_| DenseMatrixError::InvalidGraph)?;
        Ok(DenseMatrixForward {
            graph,
            input,
            output: current.id,
            checkpoint_step: self.step(),
        })
    }
}

fn validate_budget(layers: &[DenseLayer], rows: u32) -> Result<(), DenseMatrixError> {
    if !(1..=MAX_ROWS).contains(&rows) {
        return Err(DenseMatrixError::BatchRows);
    }
    if layers.len() > MAX_LAYERS {
        return Err(DenseMatrixError::TensorBudget);
    }
    let first_cols = width(layers[0].weights.len())?;
    let mut elements = tensor_elements(rows, first_cols)?;
    for layer in layers {
        let activation_slots = match layer.activation {
            Activation::Linear => 0,
            Activation::Tanh => 1,
            Activation::Relu | Activation::Sigmoid => {
                return Err(DenseMatrixError::UnsupportedActivation);
            }
        };
        let fan_in = width(layer.weights.len())?;
        let fan_out = width(layer.biases.len())?;
        let weights = tensor_elements(fan_in, fan_out)?;
        let result = tensor_elements(rows, fan_out)?;
        let broadcast_slots = u64::from(rows != 1);

        // Each encoded constant gets a separate Const output. Other slots
        // are MatMul, Add, optional Broadcast, and optional Tanh results.
        elements += 2 * weights
            + 2 * u64::from(fan_out)
            + (2 + broadcast_slots + activation_slots) * result;
        if elements > MAX_GRAPH_ELEMENTS {
            return Err(DenseMatrixError::TensorBudget);
        }
    }
    Ok(())
}

fn width(value: usize) -> Result<u32, DenseMatrixError> {
    if value <= MAX_WIDTH {
        Ok(value as u32)
    } else {
        Err(DenseMatrixError::TensorBudget)
    }
}

fn tensor_elements(rows: u32, cols: u32) -> Result<u64, DenseMatrixError> {
    let elements = u64::from(rows) * u64::from(cols);
    if elements <= MAX_TENSOR_ELEMENTS {
        Ok(elements)
    } else {
        Err(DenseMatrixError::TensorBudget)
    }
}

fn encode_f32<'a>(
    values: impl Iterator<Item = &'a f64>,
    element_count: usize,
) -> Result<Vec<u8>, DenseMatrixError> {
    let mut data = Vec::with_capacity(element_count * 4);
    for &value in values {
        let rounded = value as f32;
        if !rounded.is_finite() {
            return Err(DenseMatrixError::NonFiniteF32);
        }
        data.extend_from_slice(&rounded.to_le_bytes());
    }
    Ok(data)
}
