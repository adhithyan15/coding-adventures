package neuralframework

import "math"

// AdamWCell holds one weight and its uncorrected first and second moments.
type AdamWCell struct {
	Weight   float32
	Mean     float32
	Variance float32
}

// AdamWStep supplies scalars for a single optimizer step. The caller advances
// both bias powers before constructing the step and shares it across all pages
// of that update.
type AdamWStep struct {
	LearningRate float32
	WeightDecay  float32
	Epsilon      float32
	Beta1        float32
	Beta2        float32
	Beta1Power   float32
	Beta2Power   float32
}

// AdamWError identifies an AdamW page refusal.
type AdamWError string

func (err AdamWError) Error() string { return string(err) }

const (
	// ErrAdamWShape reports a different number of state and gradient cells.
	ErrAdamWShape AdamWError = "AdamW page and gradient lengths differ"
	// ErrAdamWScalars reports invalid optimizer parameters or bias powers.
	ErrAdamWScalars AdamWError = "AdamW step scalars are outside the admitted domain"
	// ErrAdamWArithmetic reports invalid input words or intermediate results.
	ErrAdamWArithmetic AdamWError = "AdamW page has invalid input or arithmetic"
)

// ApplyAdamWPage updates caller-owned state with one binary32 AdamW step.
// The gradient is read-only. Every refusal leaves the entire page untouched.
// Callers keep their inputs stable for the duration of the call and manage
// their own optimizer cursor and any larger transaction across pages.
func ApplyAdamWPage(page []AdamWCell, gradient []float32, step AdamWStep) error {
	if len(page) != len(gradient) {
		return ErrAdamWShape
	}
	coefficients, ok := prepareAdamW(step)
	if !ok {
		return ErrAdamWScalars
	}

	// First check every cell, including intermediate bias corrections that
	// could overflow even when the final weight appears finite.
	for i, cell := range page {
		if _, ok := coefficients.candidate(cell, gradient[i]); !ok {
			return ErrAdamWArithmetic
		}
	}

	// The state and gradient slices cannot alias in ordinary Go. Each source
	// cell is unmodified until its own write, so the same pure computation
	// can commit the admitted bytes in place without an extra page buffer.
	for i, cell := range page {
		page[i], _ = coefficients.candidate(cell, gradient[i])
	}
	return nil
}

type adamWCoefficients struct {
	step                          AdamWStep
	meanWeight, varianceWeight    float32
	meanCorrection, varCorrection float32
	decay                         float32
}

func prepareAdamW(step AdamWStep) (adamWCoefficients, bool) {
	values := [...]float32{step.LearningRate, step.WeightDecay, step.Epsilon,
		step.Beta1, step.Beta2, step.Beta1Power, step.Beta2Power}
	for _, value := range values {
		if !adamWFinite(value) {
			return adamWCoefficients{}, false
		}
	}
	if step.LearningRate < 0 || step.WeightDecay < 0 || step.Epsilon <= 0 ||
		step.Beta1 < 0 || step.Beta1 >= 1 || step.Beta2 < 0 || step.Beta2 >= 1 ||
		step.Beta1Power < 0 || step.Beta1Power > step.Beta1 ||
		step.Beta2Power < 0 || step.Beta2Power > step.Beta2 {
		return adamWCoefficients{}, false
	}
	decayAmount := float32(step.LearningRate * step.WeightDecay)
	if !adamWFinite(decayAmount) || decayAmount > 1 {
		return adamWCoefficients{}, false
	}
	return adamWCoefficients{
		step:       step,
		meanWeight: float32(1 - step.Beta1), varianceWeight: float32(1 - step.Beta2),
		meanCorrection: float32(1 - step.Beta1Power), varCorrection: float32(1 - step.Beta2Power),
		decay: float32(1 - decayAmount),
	}, true
}

func (c adamWCoefficients) candidate(old AdamWCell, gradient float32) (AdamWCell, bool) {
	if !adamWFinite(old.Weight) || !adamWFinite(old.Mean) ||
		!adamWFinite(old.Variance) || old.Variance < 0 || !adamWFinite(gradient) {
		return AdamWCell{}, false
	}

	// Each explicit binary32 conversion fixes an operation's rounding and
	// keeps multiplication separate from addition or subtraction.
	mean := float32(float32(old.Mean*c.step.Beta1) + float32(gradient*c.meanWeight))
	square := float32(gradient * gradient)
	variance := float32(float32(old.Variance*c.step.Beta2) + float32(square*c.varianceWeight))
	meanHat := float32(mean / c.meanCorrection)
	varianceHat := float32(variance / c.varCorrection)
	deviation := float32(math.Sqrt(float64(varianceHat)))
	denominator := float32(deviation + c.step.Epsilon)
	adjustment := float32(meanHat / denominator)
	weight := float32(float32(old.Weight*c.decay) - float32(adjustment*c.step.LearningRate))

	next := AdamWCell{Weight: weight, Mean: mean, Variance: variance}
	finite := adamWFinite(mean) && adamWFinite(square) && adamWFinite(variance) &&
		adamWFinite(meanHat) && adamWFinite(varianceHat) && adamWFinite(denominator) &&
		adamWFinite(adjustment) && adamWFinite(weight)
	return next, finite
}

func adamWFinite(value float32) bool {
	return math.Float32bits(value)&0x7f800000 != 0x7f800000
}
