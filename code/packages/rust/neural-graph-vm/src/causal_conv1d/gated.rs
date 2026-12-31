//! Product-gated temporal affine filters with a pointwise readout.

use super::{
    constant, in_range, lower_causal_affine, time_inputs, validate_affine_parameters,
    CausalConv1dError, CausalConv1dParameters,
};
use matrix_ir::{Graph, GraphBuilder, TensorId};

/// Frozen coefficients for two causal filters with a shared geometry.
///
/// Each weight bank uses row-major [tap, source, destination] order,
/// oldest tap first. Each bias and gain is indexed by destination channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GatedCausalConv1dParameters<'a> {
    /// Source channels per timestep.
    pub input_channels: u32,
    /// Destination channels for both filters and the pointwise readout.
    pub output_channels: u32,
    /// Taps including the current sample.
    pub kernel_size: u32,
    /// Positive spacing in timesteps between taps.
    pub dilation: u32,
    /// Weights for the tanh branch.
    pub value_weights: &'a [f32],
    /// Initial affine biases for the tanh branch.
    pub value_biases: &'a [f32],
    /// Weights for the sigmoid branch.
    pub gate_weights: &'a [f32],
    /// Initial affine biases for the sigmoid branch.
    pub gate_biases: &'a [f32],
    /// Gains multiplying the gated product.
    pub readout_gains: &'a [f32],
    /// Biases added after multiplying by the gain.
    pub readout_biases: &'a [f32],
}

/// Validated native F32 graph with chronological tensor bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GatedCausalConv1dGraph {
    /// MatrixIR graph holding the frozen coefficients, with predictions then gates.
    pub graph: Graph,
    /// One row-major [batch, input channels] tensor per timestep.
    pub inputs: Vec<TensorId>,
    /// One row-major [batch, output channels] prediction per timestep.
    pub predictions: Vec<TensorId>,
    /// One row-major [batch, output channels] gate activation per timestep.
    pub gates: Vec<TensorId>,
}

/// Lower independent causal filters and a channelwise readout to MatrixIR.
///
/// The output at each coordinate is
/// `tanh(value_affine) * sigmoid(gate_affine) * gain + bias`.
/// The value preactivation is bounded to [−10, 10] for native tanh.
/// All tensors are F32. Use [super::encode_causal_conv1d_inputs] for
/// the finite [−32, 32] sample domain and chronological input layout.
///
/// Each filter uses oldest-to-current tap order, stride one and left-zero
/// padding. A gate or prediction depends only on the current and admitted
/// earlier samples of the same example.
pub fn build_gated_causal_conv1d_graph(
    batch: u32,
    steps: u32,
    parameters: &GatedCausalConv1dParameters<'_>,
) -> Result<GatedCausalConv1dGraph, CausalConv1dError> {
    let value = CausalConv1dParameters {
        input_channels: parameters.input_channels,
        output_channels: parameters.output_channels,
        kernel_size: parameters.kernel_size,
        dilation: parameters.dilation,
        weights: parameters.value_weights,
        biases: parameters.value_biases,
    };
    let gate = CausalConv1dParameters {
        weights: parameters.gate_weights,
        biases: parameters.gate_biases,
        ..value
    };
    validate_affine_parameters(batch, steps, &value)?;
    validate_affine_parameters(batch, steps, &gate)?;
    let channels = parameters.output_channels;
    if parameters.readout_gains.len() != channels as usize
        || parameters.readout_biases.len() != channels as usize
    {
        return Err(CausalConv1dError::ParameterLength);
    }
    if !parameters
        .readout_gains
        .iter()
        .chain(parameters.readout_biases)
        .all(in_range)
    {
        return Err(CausalConv1dError::ParameterValue);
    }

    let mut builder = GraphBuilder::new();
    let inputs = time_inputs(&mut builder, batch, steps, parameters.input_channels);
    let values = lower_causal_affine(&mut builder, &inputs, batch, &value);
    let logits = lower_causal_affine(&mut builder, &inputs, batch, &gate);
    let output_shape = [batch, channels];
    let words = (batch * channels) as usize;
    let zero = constant(&mut builder, &output_shape, &vec![0.0; words]);
    let one = constant(&mut builder, &output_shape, &vec![1.0; words]);
    let value_min = constant(&mut builder, &output_shape, &vec![-10.0; words]);
    let value_max = constant(&mut builder, &output_shape, &vec![10.0; words]);
    let gain = constant(
        &mut builder,
        &output_shape,
        &parameters.readout_gains.repeat(batch as usize),
    );
    let bias = constant(
        &mut builder,
        &output_shape,
        &parameters.readout_biases.repeat(batch as usize),
    );

    let mut predictions = Vec::with_capacity(inputs.len());
    let mut gates = Vec::with_capacity(inputs.len());
    for (value, logit) in values.iter().zip(&logits) {
        // tanh(10) is already within half the F32 gap below one.
        // Clamping keeps approximate native kernels in the finite range.
        let lower_bounded = builder.max(value, &value_min);
        let bounded_value = builder.min(&lower_bounded, &value_max);
        let activated = builder.tanh(&bounded_value);
        // Exp arguments are nonpositive even for very large finite logits.
        // This form avoids overflowing exp(-z) for a negative z.
        let magnitude = builder.abs(logit);
        let negative_magnitude = builder.neg(&magnitude);
        let tail = builder.exp(&negative_magnitude);
        let denominator = builder.add(&one, &tail);
        let nonpositive_logit = builder.min(logit, &zero);
        let numerator = builder.exp(&nonpositive_logit);
        let gate = builder.div(&numerator, &denominator);

        let product = builder.mul(&activated, &gate);
        let gained = builder.mul(&product, &gain);
        let prediction = builder.add(&gained, &bias);
        builder.output(&prediction);
        predictions.push(prediction.id);
        gates.push(gate);
    }
    for gate in &gates {
        builder.output(gate);
    }
    Ok(GatedCausalConv1dGraph {
        graph: builder.build().map_err(CausalConv1dError::InvalidGraph)?,
        inputs: inputs.into_iter().map(|tensor| tensor.id).collect(),
        predictions,
        gates: gates.into_iter().map(|tensor| tensor.id).collect(),
    })
}
