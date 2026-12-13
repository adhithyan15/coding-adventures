package midicore

import (
	"fmt"
	"math"
	"math/bits"
	"sort"
)

// Exact integer tempo-map and tick <-> microsecond / sample conversion (DAW03).
//
// All timing conversions use checked uint64 and 128-bit unsigned integer
// arithmetic so multi-segment tempo maps never accumulate floating-point
// rounding drift and can never divide by zero (CWE-369) or silently overflow
// (CWE-190).

const microsPerSecond uint64 = 1_000_000

// u128 provides exact, allocation-free, overflow-checked 128-bit unsigned
// integer arithmetic backed by Go's math/bits primitives.
type u128 struct {
	hi uint64
	lo uint64
}

func u128From64(v uint64) u128 {
	return u128{lo: v}
}

func (a u128) checkedAdd(b u128) (u128, bool) {
	lo, c := bits.Add64(a.lo, b.lo, 0)
	hi, c2 := bits.Add64(a.hi, b.hi, c)
	if c2 != 0 {
		return u128{}, false
	}
	return u128{hi: hi, lo: lo}, true
}

func (a u128) sub(b u128) u128 {
	lo, borrow := bits.Sub64(a.lo, b.lo, 0)
	hi, _ := bits.Sub64(a.hi, b.hi, borrow)
	return u128{hi: hi, lo: lo}
}

func (a u128) cmp(b u128) int {
	if a.hi < b.hi {
		return -1
	}
	if a.hi > b.hi {
		return 1
	}
	if a.lo < b.lo {
		return -1
	}
	if a.lo > b.lo {
		return 1
	}
	return 0
}

func (a u128) checkedMul64(b uint64) (u128, bool) {
	hi1, lo := bits.Mul64(a.lo, b)
	hi2, lo2 := bits.Mul64(a.hi, b)
	if hi2 != 0 {
		return u128{}, false
	}
	hi, carry := bits.Add64(hi1, lo2, 0)
	if carry != 0 {
		return u128{}, false
	}
	return u128{hi: hi, lo: lo}, true
}

// divToU64 computes floor(a / den) and verifies the quotient fits in uint64.
// Because a = a.hi * 2^64 + a.lo, floor(a / den) < 2^64 iff a.hi < den, which
// also guarantees bits.Div64 will never panic.
func (a u128) divToU64(den uint64) (uint64, bool) {
	if den == 0 || a.hi >= den {
		return 0, false
	}
	q, _ := bits.Div64(a.hi, a.lo, den)
	return q, true
}

// ValidatePPQN checks that PPQN is in 1..=32_767 (rejecting zero against CWE-369).
func ValidatePPQN(ppqn uint16) (uint16, error) {
	if ppqn < MinPPQN || ppqn > MaxPPQN {
		return 0, errInvalidParameter("ppqn", fmt.Sprintf("PPQN %d out of range %d..=%d", ppqn, MinPPQN, MaxPPQN))
	}
	return ppqn, nil
}

// ValidateTempoUs checks that SetTempo microseconds per quarter note is in 1..=16_777_215.
func ValidateTempoUs(usPerQuarter uint32) (uint32, error) {
	if usPerQuarter < MinTempoUsPerQuarter || usPerQuarter > MaxTempoUsPerQuarter {
		return 0, errInvalidParameter(
			"us_per_quarter",
			fmt.Sprintf("tempo %d us/quarter out of range %d..=%d", usPerQuarter, MinTempoUsPerQuarter, MaxTempoUsPerQuarter),
		)
	}
	return usPerQuarter, nil
}

// ValidateSampleRate checks that audio sample rate in Hertz is in 1..=384_000 (CWE-369).
func ValidateSampleRate(sampleRateHz uint32) (uint32, error) {
	if sampleRateHz < MinSampleRateHz || sampleRateHz > MaxSampleRateHz {
		return 0, errInvalidParameter(
			"sample_rate_hz",
			fmt.Sprintf("sample rate %d Hz out of range %d..=%d", sampleRateHz, MinSampleRateHz, MaxSampleRateHz),
		)
	}
	return sampleRateHz, nil
}

// BPMToUsPerQuarter converts a finite positive BPM to microseconds per quarter note (1..=16_777_215).
func BPMToUsPerQuarter(bpm float64) (uint32, error) {
	if !isFinite(bpm) || bpm <= 0.0 {
		return 0, errInvalidParameter("bpm", fmt.Sprintf("BPM must be finite and positive, got %g", bpm))
	}
	usFloat := math.Round(60_000_000.0 / bpm)
	if !isFinite(usFloat) || usFloat < float64(MinTempoUsPerQuarter) || usFloat > float64(MaxTempoUsPerQuarter) {
		return 0, errInvalidParameter("bpm", fmt.Sprintf("BPM %g yields out-of-range MIDI tempo %g us/quarter", bpm, usFloat))
	}
	return uint32(usFloat), nil
}

// MicrosCount wraps validated elapsed microseconds (Warrant composite binding).
type MicrosCount struct {
	Micros uint64
}

// SampleCount wraps validated discrete audio sample frames (Warrant composite binding).
type SampleCount struct {
	Samples uint64
}

// TicksToMicrosChecked performs exact integer conversion of deltaTicks to microseconds
// at constant tempo (CWE-190 / CWE-369).
func TicksToMicrosChecked(deltaTicks uint64, ppqn uint16, usPerQuarter uint32) (uint64, error) {
	if _, err := ValidatePPQN(ppqn); err != nil {
		return 0, err
	}
	if _, err := ValidateTempoUs(usPerQuarter); err != nil {
		return 0, err
	}
	num, ok := u128From64(deltaTicks).checkedMul64(uint64(usPerQuarter))
	if !ok {
		return 0, errArithmeticOverflow("ticks_to_micros numerator")
	}
	micros, ok := num.divToU64(uint64(ppqn))
	if !ok {
		return 0, errArithmeticOverflow("ticks_to_micros result")
	}
	return micros, nil
}

// TicksToMicrosCount is the Warrant-bound wrapper returning MicrosCount.
func TicksToMicrosCount(deltaTicks uint64, ppqn uint16, usPerQuarter uint32) (MicrosCount, error) {
	micros, err := TicksToMicrosChecked(deltaTicks, ppqn, usPerQuarter)
	if err != nil {
		return MicrosCount{}, err
	}
	return MicrosCount{Micros: micros}, nil
}

// TicksToSamplesChecked performs exact integer conversion of deltaTicks to discrete
// audio sample frames at constant tempo (CWE-190 / CWE-369).
func TicksToSamplesChecked(deltaTicks uint64, ppqn uint16, usPerQuarter, sampleRateHz uint32) (uint64, error) {
	if _, err := ValidatePPQN(ppqn); err != nil {
		return 0, err
	}
	if _, err := ValidateTempoUs(usPerQuarter); err != nil {
		return 0, err
	}
	if _, err := ValidateSampleRate(sampleRateHz); err != nil {
		return 0, err
	}
	num, ok := u128From64(deltaTicks).checkedMul64(uint64(usPerQuarter))
	if ok {
		num, ok = num.checkedMul64(uint64(sampleRateHz))
	}
	if !ok {
		return 0, errArithmeticOverflow("ticks_to_samples numerator")
	}
	// ppqn <= 32767, so ppqn * 1_000_000 <= 32_767_000_000, always fits in uint64.
	den := uint64(ppqn) * microsPerSecond
	samples, ok := num.divToU64(den)
	if !ok {
		return 0, errArithmeticOverflow("ticks_to_samples result")
	}
	return samples, nil
}

// TicksToSampleCount is the Warrant-bound wrapper returning SampleCount.
func TicksToSampleCount(deltaTicks uint64, ppqn uint16, usPerQuarter, sampleRateHz uint32) (SampleCount, error) {
	samples, err := TicksToSamplesChecked(deltaTicks, ppqn, usPerQuarter, sampleRateHz)
	if err != nil {
		return SampleCount{}, err
	}
	return SampleCount{Samples: samples}, nil
}

// MicrosToTicksChecked performs exact integer conversion of micros to MIDI ticks
// at constant tempo (CWE-190 / CWE-369).
func MicrosToTicksChecked(micros uint64, ppqn uint16, usPerQuarter uint32) (uint64, error) {
	if _, err := ValidatePPQN(ppqn); err != nil {
		return 0, err
	}
	if _, err := ValidateTempoUs(usPerQuarter); err != nil {
		return 0, err
	}
	num, ok := u128From64(micros).checkedMul64(uint64(ppqn))
	if !ok {
		return 0, errArithmeticOverflow("micros_to_ticks numerator")
	}
	ticks, ok := num.divToU64(uint64(usPerQuarter))
	if !ok {
		return 0, errArithmeticOverflow("micros_to_ticks result")
	}
	return ticks, nil
}

// SamplesToTicksChecked performs exact integer conversion of discrete audio samples
// to MIDI ticks at constant tempo (CWE-190 / CWE-369).
func SamplesToTicksChecked(samples uint64, ppqn uint16, usPerQuarter, sampleRateHz uint32) (uint64, error) {
	if _, err := ValidatePPQN(ppqn); err != nil {
		return 0, err
	}
	if _, err := ValidateTempoUs(usPerQuarter); err != nil {
		return 0, err
	}
	if _, err := ValidateSampleRate(sampleRateHz); err != nil {
		return 0, err
	}
	num, ok := u128From64(samples).checkedMul64(uint64(ppqn))
	if ok {
		num, ok = num.checkedMul64(microsPerSecond)
	}
	if !ok {
		return 0, errArithmeticOverflow("samples_to_ticks numerator")
	}
	// usPerQuarter <= 16_777_215 and sampleRateHz <= 384_000 -> product <= 6.44e12 < 2^64.
	den := uint64(usPerQuarter) * uint64(sampleRateHz)
	ticks, ok := num.divToU64(den)
	if !ok {
		return 0, errArithmeticOverflow("samples_to_ticks result")
	}
	return ticks, nil
}

// TempoChange represents a single SetTempo breakpoint at an absolute MIDI tick position.
type TempoChange struct {
	Tick                   uint64
	MicrosecondsPerQuarter uint32
}

// TempoMap is a piecewise-constant SMF tempo map with exact 128-bit rational timing conversions.
type TempoMap struct {
	ticksPerQuarter uint16
	changes         []TempoChange
}

// NewTempoMap constructs a TempoMap from ticksPerQuarter and monotonic TempoChange entries.
// Multiple entries sharing the same tick are coalesced (keeping the latest), and tick 0
// always receives a valid tempo (defaulting to 500,000 us/quarter = 120 BPM).
func NewTempoMap(ticksPerQuarter uint16, changes []TempoChange) (*TempoMap, error) {
	if _, err := ValidatePPQN(ticksPerQuarter); err != nil {
		return nil, err
	}
	if len(changes) > MaxTempoChanges {
		return nil, errLimitExceeded("MAX_TEMPO_CHANGES", len(changes), MaxTempoChanges)
	}
	normalized := make([]TempoChange, 0, len(changes)+1)
	for _, entry := range changes {
		if _, err := ValidateTempoUs(entry.MicrosecondsPerQuarter); err != nil {
			return nil, err
		}
		if len(normalized) > 0 {
			last := &normalized[len(normalized)-1]
			if entry.Tick < last.Tick {
				return nil, errInvalidParameter(
					"tempo_changes",
					fmt.Sprintf("tempo map ticks must be non-decreasing: %d < %d", entry.Tick, last.Tick),
				)
			}
			if entry.Tick == last.Tick {
				last.MicrosecondsPerQuarter = entry.MicrosecondsPerQuarter
				continue
			}
		} else if entry.Tick > 0 {
			normalized = append(normalized, TempoChange{
				Tick:                   0,
				MicrosecondsPerQuarter: DefaultTempoUsPerQuarter,
			})
		}
		normalized = append(normalized, entry)
	}
	if len(normalized) == 0 {
		normalized = append(normalized, TempoChange{
			Tick:                   0,
			MicrosecondsPerQuarter: DefaultTempoUsPerQuarter,
		})
	}
	if len(normalized) > MaxTempoChanges {
		return nil, errLimitExceeded("MAX_TEMPO_CHANGES", len(normalized), MaxTempoChanges)
	}
	return &TempoMap{
		ticksPerQuarter: ticksPerQuarter,
		changes:         normalized,
	}, nil
}

// TempoMapFromMidiFile extracts a TempoMap from all SetTempo (FF 51 03) Meta events in a MidiFile.
func TempoMapFromMidiFile(file MidiFile) (*TempoMap, error) {
	if file.Division.Kind != TimeDivTicksPerQuarter {
		return nil, errInvalidParameter("division", "TempoMap requires TicksPerQuarter (PPQN) time division")
	}
	ppqn, err := ValidatePPQN(file.Division.TicksPerQuarter)
	if err != nil {
		return nil, err
	}
	var rawChanges []TempoChange
	for _, track := range file.Tracks {
		var absTick uint64
		for _, event := range track.Events {
			nextTick, ok := checkedAddUint64(absTick, uint64(event.DeltaTicks))
			if !ok {
				return nil, errArithmeticOverflow("tempo extraction tick sum")
			}
			absTick = nextTick
			meta, err := event.Kind.AsMeta()
			if err != nil {
				return nil, err
			}
			if meta != nil && meta.Kind == MetaSetTempo {
				if len(rawChanges) >= MaxTempoChanges {
					return nil, errLimitExceeded("MAX_TEMPO_CHANGES", len(rawChanges)+1, MaxTempoChanges)
				}
				rawChanges = append(rawChanges, TempoChange{
					Tick:                   absTick,
					MicrosecondsPerQuarter: meta.MicrosecondsPerQuarter,
				})
			}
		}
	}
	sort.SliceStable(rawChanges, func(i, j int) bool {
		return rawChanges[i].Tick < rawChanges[j].Tick
	})
	return NewTempoMap(ppqn, rawChanges)
}

// TicksPerQuarter returns the PPQN resolution of this tempo map.
func (m *TempoMap) TicksPerQuarter() uint16 {
	if m == nil {
		return 0
	}
	return m.ticksPerQuarter
}

// Changes returns a copy of the normalized strictly increasing tempo-change entries.
func (m *TempoMap) Changes() []TempoChange {
	if m == nil || len(m.changes) == 0 {
		return nil
	}
	cp := make([]TempoChange, len(m.changes))
	copy(cp, m.changes)
	return cp
}

// integratedTickUsNum computes sum_i (seg_ticks_i * us_per_quarter_i) up to tick.
func (m *TempoMap) integratedTickUsNum(tick uint64) (u128, error) {
	var acc u128
	for i := range m.changes {
		segStart := m.changes[i].Tick
		if tick <= segStart {
			break
		}
		segEnd := tick
		if i+1 < len(m.changes) && m.changes[i+1].Tick < segEnd {
			segEnd = m.changes[i+1].Tick
		}
		segTicks := segEnd - segStart
		term, ok := u128From64(segTicks).checkedMul64(uint64(m.changes[i].MicrosecondsPerQuarter))
		if !ok {
			return u128{}, errArithmeticOverflow("tempo map segment numerator")
		}
		acc, ok = acc.checkedAdd(term)
		if !ok {
			return u128{}, errArithmeticOverflow("tempo map accumulated numerator")
		}
	}
	return acc, nil
}

// TickToMicros converts an absolute MIDI tick into elapsed microseconds along this tempo map.
func (m *TempoMap) TickToMicros(tick uint64) (uint64, error) {
	if m == nil {
		return 0, errInvalidParameter("tempo_map", "TempoMap receiver cannot be nil")
	}
	if _, err := ValidatePPQN(m.ticksPerQuarter); err != nil {
		return 0, err
	}
	num, err := m.integratedTickUsNum(tick)
	if err != nil {
		return 0, err
	}
	micros, ok := num.divToU64(uint64(m.ticksPerQuarter))
	if !ok {
		return 0, errArithmeticOverflow("TempoMap.TickToMicros result")
	}
	return micros, nil
}

// TickToSamples converts an absolute MIDI tick into elapsed audio sample frames at sampleRateHz.
func (m *TempoMap) TickToSamples(tick uint64, sampleRateHz uint32) (uint64, error) {
	if m == nil {
		return 0, errInvalidParameter("tempo_map", "TempoMap receiver cannot be nil")
	}
	if _, err := ValidatePPQN(m.ticksPerQuarter); err != nil {
		return 0, err
	}
	if _, err := ValidateSampleRate(sampleRateHz); err != nil {
		return 0, err
	}
	baseNum, err := m.integratedTickUsNum(tick)
	if err != nil {
		return 0, err
	}
	num, ok := baseNum.checkedMul64(uint64(sampleRateHz))
	if !ok {
		return 0, errArithmeticOverflow("TempoMap.TickToSamples numerator")
	}
	den := uint64(m.ticksPerQuarter) * microsPerSecond
	samples, ok := num.divToU64(den)
	if !ok {
		return 0, errArithmeticOverflow("TempoMap.TickToSamples result")
	}
	return samples, nil
}

// MicrosToTick converts elapsed microseconds back into the corresponding MIDI tick along this tempo map.
func (m *TempoMap) MicrosToTick(micros uint64) (uint64, error) {
	if m == nil {
		return 0, errInvalidParameter("tempo_map", "TempoMap receiver cannot be nil")
	}
	if _, err := ValidatePPQN(m.ticksPerQuarter); err != nil {
		return 0, err
	}
	targetNum, ok := u128From64(micros).checkedMul64(uint64(m.ticksPerQuarter))
	if !ok {
		return 0, errArithmeticOverflow("TempoMap.MicrosToTick target")
	}
	var acc u128
	for i := range m.changes {
		cur := m.changes[i]
		us := uint64(cur.MicrosecondsPerQuarter)
		if us == 0 {
			return 0, errInvalidParameter("us_per_quarter", "tempo cannot be zero")
		}
		if i+1 < len(m.changes) {
			next := m.changes[i+1]
			segTicks := next.Tick - cur.Tick
			segNum, ok := u128From64(segTicks).checkedMul64(us)
			if !ok {
				return 0, errArithmeticOverflow("TempoMap.MicrosToTick segment")
			}
			endAcc, ok := acc.checkedAdd(segNum)
			if !ok {
				return 0, errArithmeticOverflow("TempoMap.MicrosToTick accumulate")
			}
			if endAcc.cmp(targetNum) > 0 {
				offset, ok := targetNum.sub(acc).divToU64(us)
				if !ok {
					return 0, errArithmeticOverflow("TempoMap.MicrosToTick offset")
				}
				tickOut, ok := checkedAddUint64(cur.Tick, offset)
				if !ok {
					return 0, errArithmeticOverflow("TempoMap.MicrosToTick tick")
				}
				return tickOut, nil
			}
			acc = endAcc
		} else {
			offset, ok := targetNum.sub(acc).divToU64(us)
			if !ok {
				return 0, errArithmeticOverflow("TempoMap.MicrosToTick tail offset")
			}
			tickOut, ok := checkedAddUint64(cur.Tick, offset)
			if !ok {
				return 0, errArithmeticOverflow("TempoMap.MicrosToTick tail tick")
			}
			return tickOut, nil
		}
	}
	return 0, nil
}

// SamplesToTick converts elapsed audio samples at sampleRateHz back into the corresponding MIDI tick.
func (m *TempoMap) SamplesToTick(samples uint64, sampleRateHz uint32) (uint64, error) {
	if m == nil {
		return 0, errInvalidParameter("tempo_map", "TempoMap receiver cannot be nil")
	}
	if _, err := ValidatePPQN(m.ticksPerQuarter); err != nil {
		return 0, err
	}
	if _, err := ValidateSampleRate(sampleRateHz); err != nil {
		return 0, err
	}
	targetNum, ok := u128From64(samples).checkedMul64(uint64(m.ticksPerQuarter))
	if ok {
		targetNum, ok = targetNum.checkedMul64(microsPerSecond)
	}
	if !ok {
		return 0, errArithmeticOverflow("TempoMap.SamplesToTick target")
	}
	var acc u128
	for i := range m.changes {
		cur := m.changes[i]
		if cur.MicrosecondsPerQuarter == 0 {
			return 0, errInvalidParameter("us_per_quarter", "tempo cannot be zero")
		}
		rateFactor := uint64(cur.MicrosecondsPerQuarter) * uint64(sampleRateHz)
		if i+1 < len(m.changes) {
			next := m.changes[i+1]
			segTicks := next.Tick - cur.Tick
			segNum, ok := u128From64(segTicks).checkedMul64(rateFactor)
			if !ok {
				return 0, errArithmeticOverflow("TempoMap.SamplesToTick segment")
			}
			endAcc, ok := acc.checkedAdd(segNum)
			if !ok {
				return 0, errArithmeticOverflow("TempoMap.SamplesToTick accumulate")
			}
			if endAcc.cmp(targetNum) > 0 {
				offset, ok := targetNum.sub(acc).divToU64(rateFactor)
				if !ok {
					return 0, errArithmeticOverflow("TempoMap.SamplesToTick offset")
				}
				tickOut, ok := checkedAddUint64(cur.Tick, offset)
				if !ok {
					return 0, errArithmeticOverflow("TempoMap.SamplesToTick tick")
				}
				return tickOut, nil
			}
			acc = endAcc
		} else {
			offset, ok := targetNum.sub(acc).divToU64(rateFactor)
			if !ok {
				return 0, errArithmeticOverflow("TempoMap.SamplesToTick tail offset")
			}
			tickOut, ok := checkedAddUint64(cur.Tick, offset)
			if !ok {
				return 0, errArithmeticOverflow("TempoMap.SamplesToTick tail tick")
			}
			return tickOut, nil
		}
	}
	return 0, nil
}
