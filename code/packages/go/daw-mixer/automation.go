package dawmixer

import (
	"fmt"
	"math"
)

const expCurveK = 4.0

// AutomationCurve selects segment interpolation between AutomationPoints.
type AutomationCurve uint8

const (
	// CurveLinear linearly interpolates between adjacent breakpoints (default).
	CurveLinear AutomationCurve = iota
	// CurveStep holds the starting value until the next breakpoint timestamp.
	CurveStep
	// CurveExponential uses (exp(k*u) - 1) / (exp(k) - 1) with k = 4.0.
	CurveExponential
)

// AutomationPoint is a single breakpoint in an AutomationLane.
type AutomationPoint struct {
	TimeSeconds float64
	Value       float64
	Curve       AutomationCurve
}

// AutomationLane stores monotonic non-decreasing breakpoints up to MaxAutomationPoints.
type AutomationLane struct {
	defaultValue float64
	points       []AutomationPoint
}

// NewAutomationLane creates an empty AutomationLane evaluating to defaultValue.
func NewAutomationLane(defaultValue float64) (*AutomationLane, error) {
	def, err := ValidateFinite("default_value", defaultValue)
	if err != nil {
		return nil, err
	}
	return &AutomationLane{defaultValue: def}, nil
}

// AutomationLaneFromPoints constructs an AutomationLane from monotonic breakpoints.
func AutomationLaneFromPoints(defaultValue float64, points []AutomationPoint) (*AutomationLane, error) {
	def, err := ValidateFinite("default_value", defaultValue)
	if err != nil {
		return nil, err
	}
	if _, err := ValidateAutomationPoints(len(points)); err != nil {
		return nil, err
	}
	clean := make([]AutomationPoint, 0, len(points))
	hasPrev := false
	prevT := 0.0
	for idx, p := range points {
		cp, err := validatePoint(p)
		if err != nil {
			return nil, err
		}
		if hasPrev && cp.TimeSeconds < prevT {
			return nil, &MixerError{Kind: ErrNonMonotonicTime, Index: idx}
		}
		hasPrev = true
		prevT = cp.TimeSeconds
		clean = append(clean, cp)
	}
	return &AutomationLane{
		defaultValue: def,
		points:       clean,
	}, nil
}

// DefaultValue returns the default value emitted when the lane has no breakpoints.
func (l *AutomationLane) DefaultValue() float64 {
	if l == nil {
		return 0.0
	}
	return l.defaultValue
}

// Points returns a copy of the validated breakpoints in non-decreasing timestamp order.
func (l *AutomationLane) Points() []AutomationPoint {
	if l == nil {
		return nil
	}
	out := make([]AutomationPoint, len(l.points))
	copy(out, l.points)
	return out
}

// AddPoint appends a breakpoint, enforcing capacity, finiteness, and monotonic time.
func (l *AutomationLane) AddPoint(point AutomationPoint) error {
	if l == nil {
		return &MixerError{Kind: ErrZeroDimension, Field: "automation_lane"}
	}
	if len(l.points) >= MaxAutomationPoints {
		return &MixerError{
			Kind:   ErrLimitExceeded,
			Limit:  "MAX_AUTOMATION_POINTS",
			Actual: len(l.points) + 1,
			Max:    MaxAutomationPoints,
		}
	}
	cp, err := validatePoint(point)
	if err != nil {
		return err
	}
	if len(l.points) > 0 {
		last := l.points[len(l.points)-1]
		if cp.TimeSeconds < last.TimeSeconds {
			return &MixerError{Kind: ErrNonMonotonicTime, Index: len(l.points)}
		}
	}
	l.points = append(l.points, cp)
	return nil
}

// ValueAtTime evaluates the automation lane at timeSeconds using iterative binary search.
func (l *AutomationLane) ValueAtTime(timeSeconds float64) (float64, error) {
	if l == nil {
		return 0, &MixerError{Kind: ErrZeroDimension, Field: "automation_lane"}
	}
	t, err := validateTimestamp("time_seconds", timeSeconds)
	if err != nil {
		return 0, err
	}
	return l.valueAtTimeUnboundedUpper(t)
}

// RenderBlock renders a sample-accurate block of automation values starting at
// startTimeSeconds. Atomic: out is only mutated after every sample succeeds.
func (l *AutomationLane) RenderBlock(startTimeSeconds, sampleRateHz float64, out []float64) error {
	if l == nil {
		return &MixerError{Kind: ErrZeroDimension, Field: "automation_lane"}
	}
	t0, err := validateTimestamp("start_time_seconds", startTimeSeconds)
	if err != nil {
		return err
	}
	sr, err := ValidateSampleRate(sampleRateHz)
	if err != nil {
		return err
	}
	frames, err := ValidateFrames(len(out))
	if err != nil {
		return err
	}

	rendered := make([]float64, frames)
	for i := 0; i < frames; i++ {
		t := t0 + float64(i)/sr
		if !isFinite64(t) {
			return &MixerError{Kind: ErrNonFiniteOutput}
		}
		v, err := l.valueAtTimeUnboundedUpper(t)
		if err != nil {
			return err
		}
		rendered[i] = v
	}
	copy(out, rendered)
	return nil
}

func (l *AutomationLane) valueAtTimeUnboundedUpper(t float64) (float64, error) {
	if !isFinite64(t) || t < 0.0 {
		return 0, &MixerError{Kind: ErrNonFiniteOutput}
	}
	if len(l.points) == 0 {
		return l.defaultValue, nil
	}
	if t < l.points[0].TimeSeconds {
		return l.points[0].Value, nil
	}
	lastIdx := len(l.points) - 1
	if t >= l.points[lastIdx].TimeSeconds {
		return l.points[lastIdx].Value, nil
	}

	// Iterative binary search: first index with TimeSeconds > t.
	lo, hi := 0, len(l.points)
	for lo < hi {
		mid := lo + (hi-lo)/2
		if l.points[mid].TimeSeconds <= t {
			lo = mid + 1
		} else {
			hi = mid
		}
	}
	p0 := l.points[lo-1]
	p1 := l.points[lo]
	dt := p1.TimeSeconds - p0.TimeSeconds
	if dt <= 0.0 || !isFinite64(dt) {
		return p0.Value, nil
	}
	u := clamp64((t-p0.TimeSeconds)/dt, 0.0, 1.0)
	return interpolateSegment(p0.Value, p1.Value, u, p0.Curve)
}

func validateTimestamp(field string, t float64) (float64, error) {
	if !isFinite64(t) {
		return 0, &MixerError{Kind: ErrNonFiniteInput, Field: field}
	}
	if t < 0.0 || t > MaxAutomationSeconds {
		return 0, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  field,
			Detail: fmt.Sprintf("%g not in [0.0, %g]", t, MaxAutomationSeconds),
		}
	}
	return flushDenormalUnchecked(t), nil
}

func validatePoint(point AutomationPoint) (AutomationPoint, error) {
	if point.Curve > CurveExponential {
		return AutomationPoint{}, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "curve",
			Detail: fmt.Sprintf("unsupported curve %d", point.Curve),
		}
	}
	t, err := validateTimestamp("time_seconds", point.TimeSeconds)
	if err != nil {
		return AutomationPoint{}, err
	}
	v, err := ValidateFinite("value", point.Value)
	if err != nil {
		return AutomationPoint{}, err
	}
	return AutomationPoint{
		TimeSeconds: t,
		Value:       v,
		Curve:       point.Curve,
	}, nil
}

func interpolateSegment(v0, v1, u float64, curve AutomationCurve) (float64, error) {
	if v0 == v1 {
		return flushDenormalUnchecked(v0), nil
	}
	var s float64
	switch curve {
	case CurveStep:
		if u >= 1.0 {
			s = 1.0
		} else {
			s = 0.0
		}
	case CurveLinear:
		s = u
	case CurveExponential:
		denom := math.Expm1(expCurveK)
		s = clamp64(math.Expm1(expCurveK*u)/denom, 0.0, 1.0)
	default:
		return 0, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "curve",
			Detail: fmt.Sprintf("unsupported curve %d", curve),
		}
	}
	if s == 0.0 {
		return flushDenormalUnchecked(v0), nil
	}
	if s == 1.0 {
		return flushDenormalUnchecked(v1), nil
	}

	diff := v1 - v0
	var raw float64
	if isFinite64(diff) {
		raw = v0 + diff*s
	} else {
		raw = (1.0-s)*v0 + s*v1
	}
	if !isFinite64(raw) {
		return 0, &MixerError{Kind: ErrNonFiniteOutput}
	}
	return flushDenormalUnchecked(raw), nil
}
