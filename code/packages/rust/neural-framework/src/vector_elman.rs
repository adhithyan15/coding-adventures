//! Bounded scalar-input Elman encoder with a vector tanh state.

use super::{finite, rate, Error, Grid};

const MAX_STEPS: usize = 64;
const MAX_STATE_WIDTH: usize = 16;

/// F64 weights and biases shared by every step.
#[derive(Clone, Debug, PartialEq)]
pub struct VectorElmanParameters {
    /// One multiplier per destination coordinate for the current scalar input.
    pub input_weights: Vec<f64>,
    /// Source-by-destination weights for the preceding state.
    pub recurrent_weights: Grid,
    /// One offset per destination coordinate.
    pub biases: Vec<f64>,
}

/// Detached derivatives of the final half-squared loss.
#[derive(Clone, Debug, PartialEq)]
pub struct VectorElmanGradients {
    /// Final encoded state, one value per coordinate.
    pub prediction: Vec<f64>,
    /// Half the sum of squared final-state errors.
    pub loss: f64,
    /// Derivatives of all shared parameters.
    pub parameter_gradients: VectorElmanParameters,
    /// One derivative per scalar sample, in time order.
    pub input_gradients: Vec<f64>,
    /// One derivative per coordinate of the supplied initial state.
    pub initial_state_gradient: Vec<f64>,
}

/// One fixed-length sequence encoder with a bounded vector state.
///
/// Callers supply the initial state on each call. A model stores only
/// its parameters and step count.
#[derive(Clone, Debug, PartialEq)]
pub struct VectorElman {
    steps: usize,
    parameters: VectorElmanParameters,
}

impl VectorElman {
    /// Construct a finite model with 1–64 steps and 1–16 state coordinates.
    pub fn new(steps: usize, parameters: VectorElmanParameters) -> Result<Self, Error> {
        let width = parameters.biases.len();
        if !(1..=MAX_STEPS).contains(&steps)
            || !(1..=MAX_STATE_WIDTH).contains(&width)
            || parameters.input_weights.len() != width
            || parameters.recurrent_weights.len() != width
            || parameters
                .recurrent_weights
                .iter()
                .any(|row| row.len() != width)
        {
            return Err(Error::Shape);
        }
        for &value in parameters
            .input_weights
            .iter()
            .chain(&parameters.biases)
            .chain(parameters.recurrent_weights.iter().flatten())
        {
            finite(value)?;
        }
        Ok(Self { steps, parameters })
    }

    /// Return an owned snapshot of the parameters.
    pub fn parameters(&self) -> VectorElmanParameters {
        self.parameters.clone()
    }

    /// Encode one sequence into its final state.
    pub fn predict(&self, inputs: &[f64], initial_state: &[f64]) -> Result<Vec<f64>, Error> {
        let mut tape = self.forward(inputs, initial_state)?;
        Ok(tape.swap_remove(self.steps))
    }

    fn forward(&self, inputs: &[f64], initial_state: &[f64]) -> Result<Grid, Error> {
        let width = self.parameters.biases.len();
        if inputs.len() != self.steps || initial_state.len() != width {
            return Err(Error::Shape);
        }
        for &value in inputs.iter().chain(initial_state) {
            finite(value)?;
        }

        let mut tape = Vec::with_capacity(self.steps + 1);
        tape.push(initial_state.to_vec());
        for (time, &input) in inputs.iter().enumerate() {
            let previous = &tape[time];
            let mut next = Vec::with_capacity(width);
            for (destination, (&input_weight, &bias)) in self
                .parameters
                .input_weights
                .iter()
                .zip(&self.parameters.biases)
                .enumerate()
            {
                let sample = finite(input * input_weight)?;
                let feedback = self
                    .parameters
                    .recurrent_weights
                    .iter()
                    .zip(previous)
                    .try_fold(0.0, |sum, (row, &state)| {
                        finite(sum + state * row[destination])
                    })?;
                let raw = finite(finite(sample + feedback)? + bias)?;
                next.push(finite(raw.tanh())?);
            }
            tape.push(next);
        }
        Ok(tape)
    }

    /// Differentiate all uses of the shared cell and return owned arrays.
    pub fn gradients(
        &self,
        inputs: &[f64],
        initial_state: &[f64],
        target: &[f64],
    ) -> Result<VectorElmanGradients, Error> {
        let width = self.parameters.biases.len();
        if target.len() != width {
            return Err(Error::Shape);
        }
        let tape = self.forward(inputs, initial_state)?;
        let prediction = tape[self.steps].clone();
        let mut upstream = Vec::with_capacity(width);
        let mut squared_error = 0.0;
        for (&value, &expected) in prediction.iter().zip(target) {
            let error = finite(value - finite(expected)?)?;
            squared_error = finite(squared_error + error * error)?;
            upstream.push(error);
        }
        let loss = 0.5 * squared_error;
        let mut parameter_gradients = VectorElmanParameters {
            input_weights: vec![0.0; width],
            recurrent_weights: vec![vec![0.0; width]; width],
            biases: vec![0.0; width],
        };
        let mut input_gradients = vec![0.0; self.steps];
        let mut deltas = vec![0.0; width];

        for ((&sample, pair), input_gradient) in inputs
            .iter()
            .zip(tape.windows(2))
            .zip(&mut input_gradients)
            .rev()
        {
            let (previous, state) = (&pair[0], &pair[1]);
            for ((delta, &incoming), &value) in deltas.iter_mut().zip(&upstream).zip(state) {
                *delta = finite(incoming * (1.0 - value * value))?;
            }
            for (destination, &delta) in deltas.iter().enumerate() {
                let input_weight = &mut parameter_gradients.input_weights[destination];
                *input_weight = finite(*input_weight + sample * delta)?;
                let bias = &mut parameter_gradients.biases[destination];
                *bias = finite(*bias + delta)?;
                *input_gradient =
                    finite(*input_gradient + self.parameters.input_weights[destination] * delta)?;
            }
            // Each recurrent row belongs to the preceding state. Form
            // its adjoint using every destination before moving back in time.
            for (((weights, gradients), &prior), carry) in self
                .parameters
                .recurrent_weights
                .iter()
                .zip(&mut parameter_gradients.recurrent_weights)
                .zip(previous)
                .zip(&mut upstream)
            {
                let mut sum = 0.0;
                for ((&weight, gradient), &delta) in weights.iter().zip(gradients).zip(&deltas) {
                    *gradient = finite(*gradient + prior * delta)?;
                    sum = finite(sum + weight * delta)?;
                }
                *carry = sum;
            }
        }

        Ok(VectorElmanGradients {
            prediction,
            loss,
            parameter_gradients,
            input_gradients,
            initial_state_gradient: upstream,
        })
    }

    /// Apply checked SGD, returning derivatives from before the update.
    ///
    /// Commit only if the candidate can evaluate the complete gradient
    /// on the same example. A returned error preserves the parameters.
    pub fn train_step(
        &mut self,
        inputs: &[f64],
        initial_state: &[f64],
        target: &[f64],
        learning_rate: f64,
    ) -> Result<VectorElmanGradients, Error> {
        rate(learning_rate)?;
        let report = self.gradients(inputs, initial_state, target)?;
        let gradient = &report.parameter_gradients;
        let mut candidate = self.clone();
        let fitted = &mut candidate.parameters;
        update(
            &mut fitted.input_weights,
            &gradient.input_weights,
            learning_rate,
        )?;
        update(&mut fitted.biases, &gradient.biases, learning_rate)?;
        for (weights, gradient) in fitted
            .recurrent_weights
            .iter_mut()
            .zip(&gradient.recurrent_weights)
        {
            update(weights, gradient, learning_rate)?;
        }
        candidate.gradients(inputs, initial_state, target)?;
        *self = candidate;
        Ok(report)
    }
}

fn update(parameters: &mut [f64], gradients: &[f64], learning_rate: f64) -> Result<(), Error> {
    for (value, &gradient) in parameters.iter_mut().zip(gradients) {
        *value = finite(*value - learning_rate * gradient)?;
    }
    Ok(())
}
