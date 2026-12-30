//! Fixed-length scalar Elman recurrence and one-sequence CPU SGD.

use super::{finite, rate, Activation, Error};

/// Maximum length of a supported recurrent sequence.
pub const MAX_ELMAN_STEPS: usize = 1024;

/// Three scalar parameters shared by every application of the cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElmanParameters {
    /// Multiplier for the input at the current step.
    pub input_weight: f64,
    /// Multiplier for the state from the preceding step.
    pub recurrent_weight: f64,
    /// Offset added before applying the activation.
    pub bias: f64,
}

/// Owned report at the parameters before the optimizer update.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElmanGradients {
    /// The final recurrent state.
    pub prediction: f64,
    /// Half the squared difference between prediction and target.
    pub loss: f64,
    /// Gradients summed across uses of the shared parameters.
    pub parameter_gradients: ElmanParameters,
    /// The derivative of the loss with respect to the supplied initial state.
    pub initial_state_gradient: f64,
}

/// One shared recurrent cell with a fixed number of execution steps.
///
/// Each call takes its own initial state. Training retains only parameters,
/// the activation and the configured sequence length.
#[derive(Clone, Debug, PartialEq)]
pub struct ScalarElman {
    steps: usize,
    parameters: ElmanParameters,
    activation: Activation,
}

struct SavedStep {
    previous: f64,
    raw: f64,
    state: f64,
}

impl ScalarElman {
    /// Construct a model with finite parameters and 1 to 1,024 steps.
    pub fn new(
        steps: usize,
        parameters: ElmanParameters,
        activation: Activation,
    ) -> Result<Self, Error> {
        if !(1..=MAX_ELMAN_STEPS).contains(&steps) {
            return Err(Error::Shape);
        }
        finite(parameters.input_weight)?;
        finite(parameters.recurrent_weight)?;
        finite(parameters.bias)?;
        Ok(Self {
            steps,
            parameters,
            activation,
        })
    }

    /// Return a copy of the currently committed parameters.
    pub fn parameters(&self) -> ElmanParameters {
        self.parameters
    }

    /// Evaluate the final state for one sequence of the configured length.
    pub fn predict(&self, inputs: &[f64], initial_state: f64) -> Result<f64, Error> {
        self.forward(inputs, initial_state, |_| {})
    }

    fn forward(
        &self,
        inputs: &[f64],
        initial_state: f64,
        mut save: impl FnMut(SavedStep),
    ) -> Result<f64, Error> {
        if inputs.len() != self.steps {
            return Err(Error::Shape);
        }
        let mut state = finite(initial_state)?;
        for &input in inputs {
            let previous = state;
            let input_product = finite(self.parameters.input_weight * finite(input)?)?;
            let recurrent_product = finite(self.parameters.recurrent_weight * previous)?;
            let raw = finite(finite(input_product + recurrent_product)? + self.parameters.bias)?;
            state = finite(self.activation.apply(raw))?;
            save(SavedStep {
                previous,
                raw,
                state,
            });
        }
        Ok(state)
    }

    /// Differentiate the final half-square loss through all shared cell uses.
    pub fn gradients(
        &self,
        inputs: &[f64],
        initial_state: f64,
        target: f64,
    ) -> Result<ElmanGradients, Error> {
        let target = finite(target)?;
        let mut saved = Vec::new();
        let prediction = self.forward(inputs, initial_state, |step| saved.push(step))?;
        let mut upstream = finite(prediction - target)?;
        let loss = finite(0.5 * (upstream * upstream))?;
        let mut parameter_gradients = ElmanParameters {
            input_weight: 0.0,
            recurrent_weight: 0.0,
            bias: 0.0,
        };
        // The loss seeds only the final step. Each earlier step receives
        // the contribution from the state it supplied to the next cell.
        for (&input, step) in inputs.iter().zip(&saved).rev() {
            let delta = finite(upstream * self.activation.derivative(step.raw, step.state))?;
            parameter_gradients.input_weight =
                finite(parameter_gradients.input_weight + delta * input)?;
            parameter_gradients.recurrent_weight =
                finite(parameter_gradients.recurrent_weight + delta * step.previous)?;
            parameter_gradients.bias = finite(parameter_gradients.bias + delta)?;
            upstream = finite(delta * self.parameters.recurrent_weight)?;
        }
        Ok(ElmanGradients {
            prediction,
            loss,
            parameter_gradients,
            initial_state_gradient: upstream,
        })
    }

    /// Apply one checked SGD update and return its pre-update report.
    ///
    /// Re-evaluate the proposed state on the same sequence before committing.
    pub fn train_step(
        &mut self,
        inputs: &[f64],
        initial_state: f64,
        target: f64,
        learning_rate: f64,
    ) -> Result<ElmanGradients, Error> {
        rate(learning_rate)?;
        let report = self.gradients(inputs, initial_state, target)?;
        let gradient = report.parameter_gradients;
        let parameters = ElmanParameters {
            input_weight: finite(
                self.parameters.input_weight - learning_rate * gradient.input_weight,
            )?,
            recurrent_weight: finite(
                self.parameters.recurrent_weight - learning_rate * gradient.recurrent_weight,
            )?,
            bias: finite(self.parameters.bias - learning_rate * gradient.bias)?,
        };
        // Check the complete candidate, including the backward walk. A
        // finite weight can still overflow on this input or its gradient.
        let candidate = Self {
            parameters,
            ..self.clone()
        };
        candidate.gradients(inputs, initial_state, target)?;
        self.parameters = parameters;
        Ok(report)
    }
}
