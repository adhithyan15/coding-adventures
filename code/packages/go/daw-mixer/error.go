// Package dawmixer implements deterministic studio mixing, acyclic bus
// routing, sample-accurate automation, 4x polyphase true-peak metering, and
// brickwall safety limiting (DAW02).
//
// # Zero-CVE Security Invariants
//
//   - CWE-20: All floating-point inputs are validated with isFinite64; non-finite
//     inputs fail closed, and subnormals (< 1e-30) and -0.0 flush to +0.0.
//   - CWE-190 / CWE-369: Checked integer arithmetic guards all sample-count
//     allocations, and zero sample rates, zero dimensions, zero gains in
//     LinearToDB, and zero-dt automation intervals are handled cleanly.
//   - CWE-400 / CWE-674 / CWE-835: Upfront Max* bounds and strictly iterative
//     Kahn topological sorting reject routing cycles atomically.
//   - CWE-681: Safe float64 -> float32 and float64 -> int16 narrowing clamps
//     before casting and rejects NaN / +-Inf.
package dawmixer

import (
	"errors"
	"fmt"
	"math"
)

const (
	// MaxChannels is the maximum channel count in an AudioBlock (CWE-400).
	MaxChannels = 16

	// MaxBlockFrames is the maximum frame count per AudioBlock or render call (CWE-400).
	MaxBlockFrames = 65536

	// MaxSampleRateHz is the maximum supported sample rate in Hz (CWE-400).
	MaxSampleRateHz = 384000.0

	// MinSampleRateHz is the minimum supported sample rate in Hz (CWE-369).
	MinSampleRateHz = 1.0

	// MaxBuses is the maximum number of buses in a StudioMixer (CWE-400).
	MaxBuses = 32

	// MaxStrips is the maximum number of channel strips in a StudioMixer (CWE-400).
	MaxStrips = 128

	// MaxSends is the maximum total aux sends across strips and buses (CWE-400).
	MaxSends = 256

	// MaxAutomationPoints is the maximum breakpoints in an AutomationLane (CWE-400).
	MaxAutomationPoints = 65536

	// MaxAutomationSeconds is the maximum automation timestamp (24 hours, CWE-190/CWE-400).
	MaxAutomationSeconds = 86400.0

	// MinGainDB is the minimum dBFS gain accepted by dB setters (CWE-20).
	MinGainDB = -144.0

	// MaxGainDB is the maximum dBFS gain accepted by dB setters (CWE-20).
	MaxGainDB = 24.0

	// MinGainLinear is digital silence (CWE-20).
	MinGainLinear = 0.0

	// MaxGainLinear is the maximum linear gain (16.0 ~= +24.08 dB, CWE-20).
	MaxGainLinear = 16.0

	// MaxLookaheadSeconds is the maximum lookahead window for SafetyLimiter (CWE-400).
	MaxLookaheadSeconds = 0.02

	// MinReleaseSeconds is the minimum release time for SafetyLimiter (CWE-369).
	MinReleaseSeconds = 0.001

	// MaxReleaseSeconds is the maximum release time for SafetyLimiter (CWE-400).
	MaxReleaseSeconds = 5.0

	// SubnormalThreshold is the FTZ threshold for float64 samples (CWE-20).
	SubnormalThreshold = 1.0e-30

	// SubnormalThresholdF32 is the FTZ threshold for narrowed float32 samples (CWE-20/CWE-681).
	SubnormalThresholdF32 float32 = 1.0e-20
)

// Sentinel errors compatible with errors.Is.
var (
	ErrNonFiniteInput    = errors.New("non-finite floating-point input")
	ErrOutOfRange        = errors.New("parameter out of range")
	ErrZeroDivision      = errors.New("divisor must be non-zero")
	ErrZeroDimension     = errors.New("dimension must be greater than zero")
	ErrLimitExceeded     = errors.New("resource limit exceeded")
	ErrCheckedOverflow   = errors.New("integer arithmetic overflow")
	ErrDimensionMismatch = errors.New("dimension mismatch")
	ErrNonMonotonicTime  = errors.New("automation timestamp is non-monotonic")
	ErrCycleDetected     = errors.New("bus routing edge introduces a feedback cycle")
	ErrInvalidRouting    = errors.New("invalid mixer routing")
	ErrNonFiniteOutput   = errors.New("mixer computation produced non-finite output")
)

// MixerError is the structured error returned by all dawmixer operations.
type MixerError struct {
	Kind     error
	Field    string
	Detail   string
	Limit    string
	Actual   int
	Max      int
	Expected string
	Got      string
	Index    int
	Source   int
	Target   int
}

// Error implements the error interface.
func (e *MixerError) Error() string {
	if e == nil {
		return "<nil>"
	}
	switch e.Kind {
	case ErrNonFiniteInput:
		return fmt.Sprintf("non-finite floating-point input for '%s'", e.Field)
	case ErrOutOfRange:
		return fmt.Sprintf("parameter '%s' out of range: %s", e.Field, e.Detail)
	case ErrZeroDivision:
		return fmt.Sprintf("divisor '%s' must be non-zero", e.Field)
	case ErrZeroDimension:
		return fmt.Sprintf("dimension '%s' must be greater than zero", e.Field)
	case ErrLimitExceeded:
		return fmt.Sprintf("limit '%s' exceeded: %d > %d", e.Limit, e.Actual, e.Max)
	case ErrCheckedOverflow:
		return fmt.Sprintf("integer arithmetic overflow in '%s'", e.Field)
	case ErrDimensionMismatch:
		return fmt.Sprintf("dimension mismatch: expected %s, got %s", e.Expected, e.Got)
	case ErrNonMonotonicTime:
		return fmt.Sprintf("automation breakpoint timestamp at index %d is non-monotonic", e.Index)
	case ErrCycleDetected:
		return fmt.Sprintf("bus routing edge %d -> %d introduces a feedback cycle", e.Source, e.Target)
	case ErrInvalidRouting:
		return fmt.Sprintf("invalid mixer routing: %s", e.Detail)
	case ErrNonFiniteOutput:
		return "mixer computation produced non-finite output"
	default:
		if e.Kind != nil {
			return e.Kind.Error()
		}
		return "mixer error"
	}
}

// Unwrap returns the underlying sentinel error for errors.Is matching.
func (e *MixerError) Unwrap() error {
	if e == nil {
		return nil
	}
	return e.Kind
}

func isFinite64(x float64) bool {
	return !math.IsNaN(x) && !math.IsInf(x, 0)
}

func isFinite32(x float32) bool {
	f := float64(x)
	return !math.IsNaN(f) && !math.IsInf(f, 0)
}

func flushDenormalUnchecked(x float64) float64 {
	if !isFinite64(x) || x == 0.0 || math.Abs(x) < SubnormalThreshold {
		return 0.0
	}
	return x
}

func flushDenormalF32Unchecked(x float32) float32 {
	if !isFinite32(x) || x == 0.0 || float32(math.Abs(float64(x))) < SubnormalThresholdF32 {
		return 0.0
	}
	return x
}

// FlushDenormal canonicalizes IEEE 754 subnormals, -0.0, and |x| < SubnormalThreshold
// to +0.0. Returns ErrNonFiniteOutput if x is NaN or +-Inf.
func FlushDenormal(x float64) (float64, error) {
	if !isFinite64(x) {
		return 0, &MixerError{Kind: ErrNonFiniteOutput}
	}
	return flushDenormalUnchecked(x), nil
}

// ValidateFinite verifies that x is finite and flushes subnormals / -0.0 to +0.0.
func ValidateFinite(field string, x float64) (float64, error) {
	if !isFinite64(x) {
		return 0, &MixerError{Kind: ErrNonFiniteInput, Field: field}
	}
	return flushDenormalUnchecked(x), nil
}

// ValidateSampleRate validates a sample rate in [MinSampleRateHz, MaxSampleRateHz].
func ValidateSampleRate(rateHz float64) (float64, error) {
	if !isFinite64(rateHz) {
		return 0, &MixerError{Kind: ErrNonFiniteInput, Field: "sample_rate_hz"}
	}
	if rateHz == 0.0 {
		return 0, &MixerError{Kind: ErrZeroDivision, Field: "sample_rate_hz"}
	}
	if rateHz < MinSampleRateHz || rateHz > MaxSampleRateHz {
		return 0, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "sample_rate_hz",
			Detail: fmt.Sprintf("%g not in [%g, %g]", rateHz, MinSampleRateHz, MaxSampleRateHz),
		}
	}
	return rateHz, nil
}

// ValidateChannels validates a channel count in [1, MaxChannels].
func ValidateChannels(channels int) (int, error) {
	if channels < 0 {
		return 0, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "channels",
			Detail: fmt.Sprintf("%d < 0", channels),
		}
	}
	if channels == 0 {
		return 0, &MixerError{Kind: ErrZeroDimension, Field: "channels"}
	}
	if channels > MaxChannels {
		return 0, &MixerError{
			Kind:   ErrLimitExceeded,
			Limit:  "MAX_CHANNELS",
			Actual: channels,
			Max:    MaxChannels,
		}
	}
	return channels, nil
}

// ValidateFrames validates a frame count in [1, MaxBlockFrames].
func ValidateFrames(frames int) (int, error) {
	if frames < 0 {
		return 0, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "frames",
			Detail: fmt.Sprintf("%d < 0", frames),
		}
	}
	if frames == 0 {
		return 0, &MixerError{Kind: ErrZeroDimension, Field: "frames"}
	}
	if frames > MaxBlockFrames {
		return 0, &MixerError{
			Kind:   ErrLimitExceeded,
			Limit:  "MAX_BLOCK_FRAMES",
			Actual: frames,
			Max:    MaxBlockFrames,
		}
	}
	return frames, nil
}

// CheckedSampleCount validates channels and frames and computes channels * frames
// without integer overflow.
func CheckedSampleCount(channels, frames int) (int, error) {
	ch, err := ValidateChannels(channels)
	if err != nil {
		return 0, err
	}
	fr, err := ValidateFrames(frames)
	if err != nil {
		return 0, err
	}
	if ch > math.MaxInt/fr {
		return 0, &MixerError{Kind: ErrCheckedOverflow, Field: "channels * frames"}
	}
	return ch * fr, nil
}

// CheckedBlockSamples is the warrant-named alias of CheckedSampleCount.
func CheckedBlockSamples(channels, frames int) (int, error) {
	return CheckedSampleCount(channels, frames)
}

// ValidateBusCount validates a bus count in [1, MaxBuses] per daw-mixer.warrant.
func ValidateBusCount(buses int) (int, error) {
	if buses <= 0 {
		return 0, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "bus_count",
			Detail: "bus_count must be >= 1",
		}
	}
	if buses > MaxBuses {
		return 0, &MixerError{
			Kind:   ErrLimitExceeded,
			Limit:  "MAX_BUSES",
			Actual: buses,
			Max:    MaxBuses,
		}
	}
	return buses, nil
}

// ValidateStripCount validates a strip count in [0, MaxStrips] per daw-mixer.warrant.
func ValidateStripCount(strips int) (int, error) {
	if strips < 0 {
		return 0, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "strips",
			Detail: fmt.Sprintf("%d < 0", strips),
		}
	}
	if strips > MaxStrips {
		return 0, &MixerError{
			Kind:   ErrLimitExceeded,
			Limit:  "MAX_STRIPS",
			Actual: strips,
			Max:    MaxStrips,
		}
	}
	return strips, nil
}

// ValidateSendCount validates an aux send count in [0, MaxSends] per daw-mixer.warrant.
func ValidateSendCount(sends int) (int, error) {
	if sends < 0 {
		return 0, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "sends",
			Detail: fmt.Sprintf("%d < 0", sends),
		}
	}
	if sends > MaxSends {
		return 0, &MixerError{
			Kind:   ErrLimitExceeded,
			Limit:  "MAX_SENDS",
			Actual: sends,
			Max:    MaxSends,
		}
	}
	return sends, nil
}

// ValidateAutomationPoints validates an automation point count in [0, MaxAutomationPoints]
// per daw-mixer.warrant.
func ValidateAutomationPoints(points int) (int, error) {
	if points < 0 {
		return 0, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "points",
			Detail: fmt.Sprintf("%d < 0", points),
		}
	}
	if points > MaxAutomationPoints {
		return 0, &MixerError{
			Kind:   ErrLimitExceeded,
			Limit:  "MAX_AUTOMATION_POINTS",
			Actual: points,
			Max:    MaxAutomationPoints,
		}
	}
	return points, nil
}

// CheckBusEdge validates a single directed bus edge source -> target per daw-mixer.warrant.
// Self-loops (source == target) always fail with ErrCycleDetected.
func CheckBusEdge(source, target int) (bool, error) {
	if source == target {
		return false, &MixerError{Kind: ErrCycleDetected, Source: source, Target: target}
	}
	if source < 0 || source >= MaxBuses || target < 0 || target >= MaxBuses {
		return false, &MixerError{
			Kind:   ErrInvalidRouting,
			Detail: fmt.Sprintf("bus edge %d -> %d outside [0, %d)", source, target, MaxBuses),
		}
	}
	return true, nil
}

// ClampPanBps clamps an integer pan in basis points to [-10000, 10000] per daw-mixer.warrant.
func ClampPanBps(panBps int) int {
	if panBps > 10000 {
		return 10000
	}
	if panBps < -10000 {
		return -10000
	}
	return panBps
}

// ClampI16Sample clamps an integer sample to [-32768, 32767] per daw-mixer.warrant.
func ClampI16Sample(sample int) int {
	if sample > 32767 {
		return 32767
	}
	if sample < -32768 {
		return -32768
	}
	return sample
}

// FlushSubnormalAbs flushes absScaled to 0 when strictly below threshold per daw-mixer.warrant.
func FlushSubnormalAbs(absScaled, threshold uint64) uint64 {
	if absScaled < threshold {
		return 0
	}
	return absScaled
}

// ValidateGainLinear validates linear gain in [MinGainLinear, MaxGainLinear].
func ValidateGainLinear(gain float64) (float64, error) {
	if !isFinite64(gain) {
		return 0, &MixerError{Kind: ErrNonFiniteInput, Field: "gain_linear"}
	}
	// Check lower bound before FTZ flushing so negative subnormals fail closed (CWE-20).
	if gain < MinGainLinear || gain > MaxGainLinear {
		return 0, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "gain_linear",
			Detail: fmt.Sprintf("%g not in [%g, %g]", gain, MinGainLinear, MaxGainLinear),
		}
	}
	return flushDenormalUnchecked(gain), nil
}

// ValidateGainDB validates gain in dBFS in [MinGainDB, MaxGainDB].
func ValidateGainDB(db float64) (float64, error) {
	d, err := ValidateFinite("gain_db", db)
	if err != nil {
		return 0, err
	}
	if d < MinGainDB || d > MaxGainDB {
		return 0, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "gain_db",
			Detail: fmt.Sprintf("%g not in [%g, %g]", d, MinGainDB, MaxGainDB),
		}
	}
	return d, nil
}

// DBToLinear converts dBFS in [MinGainDB, MaxGainDB] to linear amplitude.
func DBToLinear(db float64) (float64, error) {
	d, err := ValidateGainDB(db)
	if err != nil {
		return 0, err
	}
	lin := math.Pow(10.0, d/20.0)
	if !isFinite64(lin) {
		return 0, &MixerError{Kind: ErrNonFiniteOutput}
	}
	return flushDenormalUnchecked(lin), nil
}

// LinearToDB converts linear gain in (0, MaxGainLinear] to dBFS.
func LinearToDB(gain float64) (float64, error) {
	g, err := ValidateGainLinear(gain)
	if err != nil {
		return 0, err
	}
	if g == 0.0 {
		return 0, &MixerError{Kind: ErrZeroDivision, Field: "gain_linear"}
	}
	db := 20.0 * math.Log10(g)
	if !isFinite64(db) {
		return 0, &MixerError{Kind: ErrNonFiniteOutput}
	}
	return flushDenormalUnchecked(db), nil
}

// ValidatePan validates pan in [-1.0, 1.0].
func ValidatePan(pan float64) (float64, error) {
	p, err := ValidateFinite("pan", pan)
	if err != nil {
		return 0, err
	}
	if p < -1.0 || p > 1.0 {
		return 0, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "pan",
			Detail: fmt.Sprintf("%g not in [-1.0, 1.0]", p),
		}
	}
	return p, nil
}

func clamp64(x, lo, hi float64) float64 {
	if x < lo {
		return lo
	}
	if x > hi {
		return hi
	}
	return x
}

// F64ToF32Audio safely narrows a float64 sample to float32 clamped in [-1.0, 1.0] (CWE-681).
func F64ToF32Audio(sample float64) (float32, error) {
	if !isFinite64(sample) {
		return 0, &MixerError{Kind: ErrNonFiniteInput, Field: "sample"}
	}
	clamped := clamp64(flushDenormalUnchecked(sample), -1.0, 1.0)
	return flushDenormalF32Unchecked(float32(clamped)), nil
}

// F64ToF32Finite safely narrows any finite float64 to finite float32 clamped to [-MaxFloat32, MaxFloat32] (CWE-681).
func F64ToF32Finite(sample float64) (float32, error) {
	if !isFinite64(sample) {
		return 0, &MixerError{Kind: ErrNonFiniteInput, Field: "sample"}
	}
	const maxF32 = float64(math.MaxFloat32)
	clamped := clamp64(flushDenormalUnchecked(sample), -maxF32, maxF32)
	return flushDenormalF32Unchecked(float32(clamped)), nil
}

// F64ToI16PCM safely narrows a normalized float64 sample in [-1.0, 1.0] to int16 PCM (CWE-681).
func F64ToI16PCM(sample float64) (int16, error) {
	if !isFinite64(sample) {
		return 0, &MixerError{Kind: ErrNonFiniteInput, Field: "sample"}
	}
	clamped := clamp64(flushDenormalUnchecked(sample), -1.0, 1.0)
	var scaled float64
	if clamped >= 0.0 {
		scaled = clamp64(math.Round(clamped*32767.0), 0.0, 32767.0)
	} else {
		scaled = clamp64(math.Round(clamped*32768.0), -32768.0, 0.0)
	}
	return int16(scaled), nil
}
