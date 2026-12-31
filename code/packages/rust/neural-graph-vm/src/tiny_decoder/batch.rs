//! Preserve the batch and chronological axes through attention. Flattening
//! token rows is reserved for operations that act on one token at a time.

use super::{
    affine, causal_mask, causal_weights, constant, decoder_logits, encode_tiny_decoder_input,
    scalar, TinyDecoderError, TinyDecoderGraph, TinyDecoderParameters, ATTENTION_WIDTH,
    LOGIT_WIDTH, STEPS, WIDTH,
};
use matrix_ir::{DType, GraphBuilder, Shape, Tensor};
use std::fmt;

/// Admitted counts of independent examples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TinyDecoderBatchSize {
    Four,
    Sixteen,
}

impl TinyDecoderBatchSize {
    pub const fn examples(self) -> usize {
        match self {
            Self::Four => 4,
            Self::Sixteen => 16,
        }
    }
}

/// Feature admission for a fixed native decoder batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TinyDecoderBatchInputError {
    WrongExampleCount { expected: usize, actual: usize },
    FeatureOutOfRange { example: usize },
}

impl fmt::Display for TinyDecoderBatchInputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongExampleCount { expected, actual } => {
                write!(
                    f,
                    "decoder batch requires {expected} examples, received {actual}"
                )
            }
            Self::FeatureOutOfRange { example } => {
                write!(
                    f,
                    "decoder batch example {example} has a feature outside [-2, 2]"
                )
            }
        }
    }
}

impl std::error::Error for TinyDecoderBatchInputError {}

/// Encode one chronological `[batch, 3, 4]` input with the same finite
/// feature bounds as the single-example entry point.
pub fn encode_tiny_decoder_batch_input(
    size: TinyDecoderBatchSize,
    features: &[[f32; 12]],
) -> Result<Vec<u8>, TinyDecoderBatchInputError> {
    let expected = size.examples();
    if features.len() != expected {
        return Err(TinyDecoderBatchInputError::WrongExampleCount {
            expected,
            actual: features.len(),
        });
    }
    let mut bytes = Vec::with_capacity(expected * 48);
    for (example, row) in features.iter().enumerate() {
        let encoded = encode_tiny_decoder_input(row)
            .map_err(|_| TinyDecoderBatchInputError::FeatureOutOfRange { example })?;
        bytes.extend_from_slice(&encoded);
    }
    Ok(bytes)
}

/// Lower four or sixteen independent fixed decoders. The input is
/// `[batch, 3, 4]` and the logits are `[batch, 3, 3]`, both row major.
/// Direct graph callers must enforce the encoder's feature bounds.
pub fn build_tiny_decoder_batch_graph(
    parameters: &TinyDecoderParameters,
    size: TinyDecoderBatchSize,
) -> Result<TinyDecoderGraph, TinyDecoderError> {
    if !parameters.within_bounds() {
        return Err(TinyDecoderError::ParameterOutOfRange);
    }
    let count = size.examples() as u32;
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, Shape::from(&[count, STEPS, WIDTH]));
    let rows = builder.reshape(&input, Shape::from(&[count * STEPS, WIDTH]));
    let context = batch_attention(&mut builder, &rows, parameters, count);
    let logits = decoder_logits(&mut builder, &rows, &context, parameters);
    let logits = builder.reshape(&logits, Shape::from(&[count, STEPS, LOGIT_WIDTH]));
    builder.output(&logits);
    Ok(TinyDecoderGraph {
        graph: builder.build().map_err(TinyDecoderError::InvalidGraph)?,
        input: input.id,
        logits: logits.id,
    })
}

fn batch_attention(
    builder: &mut GraphBuilder,
    rows: &Tensor,
    parameters: &TinyDecoderParameters,
    count: u32,
) -> Tensor {
    let query = affine(
        builder,
        rows,
        &parameters.query_weights,
        ATTENTION_WIDTH,
        None,
    );
    let key = affine(
        builder,
        rows,
        &parameters.key_weights,
        ATTENTION_WIDTH,
        None,
    );
    let value = affine(builder, rows, &parameters.value_weights, WIDTH, None);

    // Contract channels of Q and K without reshaping the batch axis into
    // the chronological axis. This needs only rank-two affine MatMul.
    let pair_shape = Shape::from(&[count, STEPS, STEPS, ATTENTION_WIDTH]);
    let query = builder.reshape(&query, Shape::from(&[count, STEPS, 1, ATTENTION_WIDTH]));
    let key = builder.reshape(&key, Shape::from(&[count, 1, STEPS, ATTENTION_WIDTH]));
    let query = builder.broadcast(&query, pair_shape.clone());
    let key = builder.broadcast(&key, pair_shape);
    let pairs = builder.mul(&query, &key);
    let raw = builder.reduce_sum(&pairs, vec![3], false);
    let scale = scalar(builder, (ATTENTION_WIDTH as f32).sqrt(), &raw.shape);
    let scores = builder.div(&raw, &scale);
    let eligible = causal_mask().repeat(count as usize);
    let weights = causal_weights(builder, &scores, &eligible, 2);

    // Canonical +1 in excluded value lanes guarantees that the exactly +0
    // weights contribute +0 regardless of the sign of a future value.
    let dimensions = [count, STEPS, STEPS, WIDTH];
    let value_shape = Shape::from(&dimensions);
    let mask: Vec<_> = eligible
        .iter()
        .flat_map(|&value| [value; WIDTH as usize])
        .collect();
    let defaults: Vec<_> = mask.iter().map(|&value| 1.0 - value).collect();
    let mask = constant(builder, &dimensions, &mask);
    let defaults = constant(builder, &dimensions, &defaults);
    let value = builder.reshape(&value, Shape::from(&[count, 1, STEPS, WIDTH]));
    let value = builder.broadcast(&value, value_shape.clone());
    let value = builder.mul(&value, &mask);
    let value = builder.add(&value, &defaults);
    let weights = builder.reshape(&weights, Shape::from(&[count, STEPS, STEPS, 1]));
    let weights = builder.broadcast(&weights, value_shape);
    let contributions = builder.mul(&weights, &value);
    let context = builder.reduce_sum(&contributions, vec![2], false);
    builder.reshape(&context, Shape::from(&[count * STEPS, WIDTH]))
}
