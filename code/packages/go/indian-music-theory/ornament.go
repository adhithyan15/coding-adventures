package indianmusictheory

import (
	"fmt"
	"math"
)

// Microtonal Ornament Curves: Meend, Gamaka, Andolan, Kan-Swar (IND01).
//
// Generates deterministic continuous pitch-bend (in cents relative to a base
// pitch) and expression curves (CC74 slide/timbre and channel pressure) with
// strict finite-float (CWE-20) and bounded-point (CWE-400) guarantees.

const (
	// MaxCurvePoints is the maximum number of points generated in any ornament curve (CWE-400).
	MaxCurvePoints = 65_536
	// MaxOrnamentDurationSeconds is the maximum duration in seconds for a single ornament curve (CWE-400).
	MaxOrnamentDurationSeconds = 60.0
	// MaxOrnamentCents is the maximum allowed pitch excursion in cents (+-4800 cents = +-4 octaves).
	MaxOrnamentCents = 4800.0
	// MaxModulationRateHz is the maximum modulation rate in Hertz for Gamaka and Andolan.
	MaxModulationRateHz = 50.0
)

// CurvePoint represents a single continuous sample on an ornament trajectory.
type CurvePoint struct {
	TimeSeconds float64
	PitchCents  float64
	TimbreCC74  uint8
	Pressure    uint8
}

// MeendKind selects the interpolation shape for Meend glides.
type MeendKind uint8

const (
	MeendLinear MeendKind = iota
	MeendSmoothCosine
	MeendEasedQuadratic
)

func validateCurveCommon(durationSeconds float64, sampleCount int) error {
	if !isFinite(durationSeconds) || durationSeconds < 1.0e-30 || durationSeconds > MaxOrnamentDurationSeconds {
		return NewInvalidInputError(fmt.Sprintf("duration_seconds must be finite and in [1e-30, %g], got %g", MaxOrnamentDurationSeconds, durationSeconds))
	}
	if sampleCount <= 0 {
		return NewInvalidInputError("sample_count must be >= 1")
	}
	if sampleCount > MaxCurvePoints {
		return NewCapacityExceededError(fmt.Sprintf("sample_count %d exceeds MAX_CURVE_POINTS (%d)", sampleCount, MaxCurvePoints))
	}
	return nil
}

func validateOrnamentCents(name string, cents float64) error {
	if !isFinite(cents) || math.Abs(cents) > MaxOrnamentCents {
		return NewInvalidInputError(fmt.Sprintf("%s must be finite and within [-%g, %g], got %g", name, MaxOrnamentCents, MaxOrnamentCents, cents))
	}
	return nil
}

func canonicalizeCurveFloat(v float64) float64 {
	if math.Abs(v) < 1.0e-30 {
		return 0.0
	}
	return v
}

func clampOrnamentCents(v float64) float64 {
	if v < -MaxOrnamentCents {
		return -MaxOrnamentCents
	}
	if v > MaxOrnamentCents {
		return MaxOrnamentCents
	}
	return canonicalizeCurveFloat(v)
}

func normalizedPhase(index, sampleCount int) float64 {
	if sampleCount <= 1 {
		return 0.0
	}
	return float64(index) / float64(sampleCount-1)
}

func unitToMidi7(v float64) uint8 {
	if v < 0.0 {
		v = 0.0
	} else if v > 1.0 {
		v = 1.0
	}
	return uint8(math.Round(v * 127.0))
}

// GenerateMeendCurve generates a continuous Meend (portamento glide) curve from startCents to endCents.
func GenerateMeendCurve(startCents, endCents, durationSeconds float64, sampleCount int, kind MeendKind) ([]CurvePoint, error) {
	if err := validateOrnamentCents("start_cents", startCents); err != nil {
		return nil, err
	}
	if err := validateOrnamentCents("end_cents", endCents); err != nil {
		return nil, err
	}
	if kind != MeendLinear && kind != MeendSmoothCosine && kind != MeendEasedQuadratic {
		return nil, NewInvalidInputError(fmt.Sprintf("unknown MeendKind %d", kind))
	}
	if err := validateCurveCommon(durationSeconds, sampleCount); err != nil {
		return nil, err
	}

	out := make([]CurvePoint, 0, sampleCount)
	for i := range sampleCount {
		u := normalizedPhase(i, sampleCount)
		var alpha float64
		switch kind {
		case MeendLinear:
			alpha = u
		case MeendSmoothCosine:
			alpha = 0.5 * (1.0 - math.Cos(math.Pi*u))
		case MeendEasedQuadratic:
			alpha = u * u
		}
		pitchCents := clampOrnamentCents(startCents + (endCents-startCents)*alpha)
		out = append(out, CurvePoint{
			TimeSeconds: canonicalizeCurveFloat(u * durationSeconds),
			PitchCents:  pitchCents,
			TimbreCC74:  unitToMidi7(0.25 + 0.5*alpha),
			Pressure:    unitToMidi7(0.5 + 0.35*math.Sin(math.Pi*u)),
		})
	}
	return out, nil
}

// GenerateGamakaCurve generates a Gamaka (Kampita) periodic pitch oscillation around centerCents.
func GenerateGamakaCurve(centerCents, depthCents, rateHz, durationSeconds float64, sampleCount int) ([]CurvePoint, error) {
	if err := validateOrnamentCents("center_cents", centerCents); err != nil {
		return nil, err
	}
	if !isFinite(depthCents) || depthCents < 0.0 || depthCents > 1200.0 {
		return nil, NewInvalidInputError(fmt.Sprintf("depth_cents must be finite and in [0, 1200], got %g", depthCents))
	}
	if !isFinite(rateHz) || rateHz < 0.0 || rateHz > MaxModulationRateHz {
		return nil, NewInvalidInputError(fmt.Sprintf("rate_hz must be finite and in [0, %g], got %g", MaxModulationRateHz, rateHz))
	}
	if err := validateCurveCommon(durationSeconds, sampleCount); err != nil {
		return nil, err
	}

	out := make([]CurvePoint, 0, sampleCount)
	for i := range sampleCount {
		u := normalizedPhase(i, sampleCount)
		t := u * durationSeconds
		env := math.Sin(math.Pi * u)
		lfo := math.Sin(2.0 * math.Pi * rateHz * t)
		pitchCents := clampOrnamentCents(centerCents + depthCents*env*lfo)
		out = append(out, CurvePoint{
			TimeSeconds: canonicalizeCurveFloat(t),
			PitchCents:  pitchCents,
			TimbreCC74:  unitToMidi7(0.5 + 0.35*lfo),
			Pressure:    unitToMidi7(0.45 + 0.45*env),
		})
	}
	return out, nil
}

// GenerateAndolanCurve generates an Andolan (slow, gentle microtonal vibrato) curve around centerCents.
func GenerateAndolanCurve(centerCents, depthCents, rateHz, durationSeconds float64, sampleCount int) ([]CurvePoint, error) {
	if err := validateOrnamentCents("center_cents", centerCents); err != nil {
		return nil, err
	}
	if !isFinite(depthCents) || depthCents < 0.0 || depthCents > 200.0 {
		return nil, NewInvalidInputError(fmt.Sprintf("andolan depth_cents must be finite and in [0, 200], got %g", depthCents))
	}
	if !isFinite(rateHz) || rateHz < 0.0 || rateHz > 10.0 {
		return nil, NewInvalidInputError(fmt.Sprintf("andolan rate_hz must be finite and in [0, 10], got %g", rateHz))
	}
	if err := validateCurveCommon(durationSeconds, sampleCount); err != nil {
		return nil, err
	}

	out := make([]CurvePoint, 0, sampleCount)
	for i := range sampleCount {
		u := normalizedPhase(i, sampleCount)
		t := u * durationSeconds
		wave := 0.5 * (1.0 - math.Cos(2.0*math.Pi*rateHz*t))
		pitchCents := clampOrnamentCents(centerCents + depthCents*wave)
		out = append(out, CurvePoint{
			TimeSeconds: canonicalizeCurveFloat(t),
			PitchCents:  pitchCents,
			TimbreCC74:  unitToMidi7(0.4 + 0.3*wave),
			Pressure:    unitToMidi7(0.55 + 0.25*wave),
		})
	}
	return out, nil
}

// GenerateKanSwarCurve generates a Kan-Swar (grace-note deflection) curve settling onto mainCents.
func GenerateKanSwarCurve(graceCents, mainCents, graceFraction, durationSeconds float64, sampleCount int) ([]CurvePoint, error) {
	if err := validateOrnamentCents("grace_cents", graceCents); err != nil {
		return nil, err
	}
	if err := validateOrnamentCents("main_cents", mainCents); err != nil {
		return nil, err
	}
	if !isFinite(graceFraction) || graceFraction < 0.01 || graceFraction > 0.5 {
		return nil, NewInvalidInputError(fmt.Sprintf("grace_fraction must be finite and in [0.01, 0.5], got %g", graceFraction))
	}
	if err := validateCurveCommon(durationSeconds, sampleCount); err != nil {
		return nil, err
	}

	out := make([]CurvePoint, 0, sampleCount)
	for i := range sampleCount {
		u := normalizedPhase(i, sampleCount)
		var pitchCents float64
		var pressure uint8
		var timbre uint8
		if u < graceFraction {
			local := u / graceFraction
			blend := 0.5 * (1.0 - math.Cos(math.Pi*local))
			pitchCents = clampOrnamentCents(graceCents + (mainCents-graceCents)*blend)
			pressure = 96
			timbre = 90
		} else {
			pitchCents = clampOrnamentCents(mainCents)
			pressure = 72
			timbre = 64
		}
		out = append(out, CurvePoint{
			TimeSeconds: canonicalizeCurveFloat(u * durationSeconds),
			PitchCents:  pitchCents,
			TimbreCC74:  timbre,
			Pressure:    pressure,
		})
	}
	return out, nil
}
