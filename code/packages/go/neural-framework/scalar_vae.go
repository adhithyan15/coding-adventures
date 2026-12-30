package neuralframework

import (
	"fmt"
	"math"
)

const maxScalarVAEBatch = 256

// ScalarVAEParameters contains the two affine encoder heads and the affine
// decoder. The same fields address a gradient in ScalarVAEBatchResult.
type ScalarVAEParameters struct {
	MeanWeight, MeanBias               float64
	LogVarianceWeight, LogVarianceBias float64
	DecoderWeight, DecoderBias         float64
}

// ScalarVAEExample is an input and the caller's saved reparameterization noise.
type ScalarVAEExample struct {
	Input, Epsilon float64
}

// ScalarVAETrace exposes one saved-sample forward pass and its objective terms.
// Residual is reconstruction minus input. KL is the unweighted divergence.
type ScalarVAETrace struct {
	Mean, LogVariance, Variance, StandardDeviation float64
	NoiseContribution, Latent, Reconstruction      float64
	Residual, ReconstructionLoss, KL, Loss         float64
}

// ScalarVAEBatchResult holds the mean objective terms and mean adjoints.
type ScalarVAEBatchResult struct {
	Loss, ReconstructionLoss, KL float64
	Gradient                     ScalarVAEParameters
}

// ScalarVAEErrorKind classifies a rejected evaluation or update.
type ScalarVAEErrorKind string

const (
	ScalarVAEInvalidParameters ScalarVAEErrorKind = "invalid scalar VAE parameters"
	ScalarVAEInvalidExample    ScalarVAEErrorKind = "invalid scalar VAE example"
	ScalarVAEInvalidBeta       ScalarVAEErrorKind = "invalid scalar VAE beta"
	ScalarVAEInvalidBatch      ScalarVAEErrorKind = "invalid scalar VAE batch size"
	ScalarVAEInvalidRate       ScalarVAEErrorKind = "invalid scalar VAE learning rate"
	ScalarVAEUpdateOutOfRange  ScalarVAEErrorKind = "scalar VAE update exceeds parameter range"
)

// ScalarVAEError reports a domain or update failure. Example is zero based,
// or -1 when the error applies to the arguments as a whole.
type ScalarVAEError struct {
	Kind    ScalarVAEErrorKind
	Example int
}

func (e *ScalarVAEError) Error() string {
	if e.Example >= 0 {
		return fmt.Sprintf("%s at index %d", e.Kind, e.Example)
	}
	return string(e.Kind)
}

func (p ScalarVAEParameters) coefficients() [6]float64 {
	return [6]float64{
		p.MeanWeight, p.MeanBias, p.LogVarianceWeight,
		p.LogVarianceBias, p.DecoderWeight, p.DecoderBias,
	}
}

func scalarVAEParameters(v [6]float64) ScalarVAEParameters {
	return ScalarVAEParameters{
		MeanWeight: v[0], MeanBias: v[1],
		LogVarianceWeight: v[2], LogVarianceBias: v[3],
		DecoderWeight: v[4], DecoderBias: v[5],
	}
}

func validScalarVAEParameters(values [6]float64) bool {
	for _, value := range values {
		if !(math.Abs(value) <= 4) {
			return false
		}
	}
	return true
}

func (p ScalarVAEParameters) validate(beta float64) error {
	if !validScalarVAEParameters(p.coefficients()) {
		return &ScalarVAEError{Kind: ScalarVAEInvalidParameters, Example: -1}
	}
	if !(0 <= beta && beta <= 1) {
		return &ScalarVAEError{Kind: ScalarVAEInvalidBeta, Example: -1}
	}
	return nil
}

func (example ScalarVAEExample) valid() bool {
	return math.Abs(example.Input) <= 2 && math.Abs(example.Epsilon) <= 2
}

// Evaluate returns one forward trace without sampling new noise.
func (p ScalarVAEParameters) Evaluate(example ScalarVAEExample, beta float64) (ScalarVAETrace, error) {
	if err := p.validate(beta); err != nil {
		return ScalarVAETrace{}, err
	}
	if !example.valid() {
		return ScalarVAETrace{}, &ScalarVAEError{Kind: ScalarVAEInvalidExample, Example: 0}
	}
	trace, _ := p.evaluate(example, beta)
	return trace, nil
}

func (p ScalarVAEParameters) evaluate(example ScalarVAEExample, beta float64) (ScalarVAETrace, float64) {
	mean := float64(example.Input*p.MeanWeight) + p.MeanBias
	logVariance := float64(example.Input*p.LogVarianceWeight) + p.LogVarianceBias
	variance := math.Exp(logVariance)
	stddev := math.Exp(0.5 * logVariance)
	noise := float64(stddev * example.Epsilon)
	latent := mean + noise
	reconstruction := float64(latent*p.DecoderWeight) + p.DecoderBias
	residual := reconstruction - example.Input
	reconstructionLoss := 0.5 * float64(residual*residual)
	varianceOffset := math.Expm1(logVariance)
	// KL separates the mean and variance penalties. Near zero, even
	// Expm1(v)-v can round away the quadratic variance penalty.
	penalty := scalarVAEVariancePenalty(logVariance, varianceOffset)
	kl := 0.5 * (float64(mean*mean) + penalty)
	loss := reconstructionLoss + float64(beta*kl)
	return ScalarVAETrace{
		Mean: mean, LogVariance: logVariance, Variance: variance, StandardDeviation: stddev,
		NoiseContribution: noise, Latent: latent, Reconstruction: reconstruction,
		Residual: residual, ReconstructionLoss: reconstructionLoss, KL: kl, Loss: loss,
	}, varianceOffset
}

func scalarVAEVariancePenalty(v, varianceOffset float64) float64 {
	if math.Abs(v) > 0.001 {
		return varianceOffset - v
	}
	// Sum from v²/2! through v⁶/6! with the common factor v²/2.
	series := 1.0/60 + float64(v/360)
	series = 1.0/12 + float64(v*series)
	series = 1.0/3 + float64(v*series)
	series = 1 + float64(v*series)
	return float64(v*(0.5*v)) * series
}

// Gradients averages the saved-noise objective and its six derivatives in
// batch order. Parameter and sample bounds keep every intermediate finite.
func (p ScalarVAEParameters) Gradients(batch []ScalarVAEExample, beta float64) (ScalarVAEBatchResult, error) {
	if err := p.validate(beta); err != nil {
		return ScalarVAEBatchResult{}, err
	}
	if len(batch) == 0 || len(batch) > maxScalarVAEBatch {
		return ScalarVAEBatchResult{}, &ScalarVAEError{Kind: ScalarVAEInvalidBatch, Example: -1}
	}
	for i, example := range batch {
		if !example.valid() {
			return ScalarVAEBatchResult{}, &ScalarVAEError{Kind: ScalarVAEInvalidExample, Example: i}
		}
	}
	var result ScalarVAEBatchResult
	var sum [6]float64
	for _, example := range batch {
		trace, varianceOffset := p.evaluate(example, beta)
		result.Loss += trace.Loss
		result.ReconstructionLoss += trace.ReconstructionLoss
		result.KL += trace.KL

		// The decoder sends its residual through the latent value.
		// Reconstruction and beta times KL then meet at each encoder head.
		latentGradient := trace.Residual * p.DecoderWeight
		meanGradient := latentGradient + float64(beta*trace.Mean)
		reconstructionLogVariance := float64(0.5*latentGradient) * trace.NoiseContribution
		regularizationLogVariance := float64(0.5*beta) * varianceOffset
		logVarianceGradient := reconstructionLogVariance + regularizationLogVariance
		row := [6]float64{
			meanGradient * example.Input,
			meanGradient,
			logVarianceGradient * example.Input,
			logVarianceGradient,
			trace.Residual * trace.Latent,
			trace.Residual,
		}
		for i, value := range row {
			sum[i] += value
		}
	}
	count := float64(len(batch))
	result.Loss /= count
	result.ReconstructionLoss /= count
	result.KL /= count
	for i := range sum {
		sum[i] /= count
	}
	result.Gradient = scalarVAEParameters(sum)
	return result, nil
}

// SGD returns a new parameter value after one update. Any rejected step
// returns the original parameters and a zero batch result.
func (p ScalarVAEParameters) SGD(batch []ScalarVAEExample, beta, rate float64) (ScalarVAEParameters, ScalarVAEBatchResult, error) {
	if !(0 < rate && rate <= 1) {
		return p, ScalarVAEBatchResult{}, &ScalarVAEError{Kind: ScalarVAEInvalidRate, Example: -1}
	}
	result, err := p.Gradients(batch, beta)
	if err != nil {
		return p, ScalarVAEBatchResult{}, err
	}
	next := p.coefficients()
	for i, grad := range result.Gradient.coefficients() {
		next[i] -= float64(rate * grad)
	}
	if !validScalarVAEParameters(next) {
		return p, ScalarVAEBatchResult{}, &ScalarVAEError{Kind: ScalarVAEUpdateOutOfRange, Example: -1}
	}
	return scalarVAEParameters(next), result, nil
}
