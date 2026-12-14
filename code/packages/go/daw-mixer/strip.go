package dawmixer

import (
	"fmt"
	"math"
)

// SoloMode selects solo behavior when toggling solo on a ChannelStrip.
type SoloMode uint8

const (
	// SoloMulti allows multiple strips to be soloed simultaneously (Solo-in-Place).
	SoloMulti SoloMode = iota
	// SoloExclusive clears solo on all other strips when soloing a strip.
	SoloExclusive
)

// AuxSend configures a pre- or post-fader routing tap from a strip or bus to another bus.
type AuxSend struct {
	BusIndex    int
	LevelLinear float64
	PreFader    bool
}

// NewAuxSend creates a validated AuxSend from a linear send level.
func NewAuxSend(busIndex int, levelLinear float64, preFader bool) (AuxSend, error) {
	if busIndex < 0 || busIndex >= MaxBuses {
		return AuxSend{}, &MixerError{
			Kind:   ErrInvalidRouting,
			Detail: fmt.Sprintf("aux send bus_index %d outside [0, %d)", busIndex, MaxBuses),
		}
	}
	level, err := ValidateGainLinear(levelLinear)
	if err != nil {
		return AuxSend{}, err
	}
	return AuxSend{
		BusIndex:    busIndex,
		LevelLinear: level,
		PreFader:    preFader,
	}, nil
}

// NewAuxSendDB creates a validated AuxSend from a dBFS send level.
func NewAuxSendDB(busIndex int, levelDB float64, preFader bool) (AuxSend, error) {
	level, err := DBToLinear(levelDB)
	if err != nil {
		return AuxSend{}, err
	}
	return NewAuxSend(busIndex, level, preFader)
}

// ConstantPowerGains computes equal-power (-3 dB center) stereo panning gains
// (left, right) for pan in [-1.0, 1.0], satisfying left^2 + right^2 == 1.0.
func ConstantPowerGains(pan float64) (float64, float64, error) {
	p, err := ValidatePan(pan)
	if err != nil {
		return 0, 0, err
	}
	if p == -1.0 {
		return 1.0, 0.0, nil
	}
	if p == 0.0 {
		return math.Sqrt2 / 2.0, math.Sqrt2 / 2.0, nil
	}
	if p == 1.0 {
		return 0.0, 1.0, nil
	}
	theta := (p + 1.0) * (math.Pi / 4.0)
	left := flushDenormalUnchecked(clamp64(math.Cos(theta), 0.0, 1.0))
	right := flushDenormalUnchecked(clamp64(math.Sin(theta), 0.0, 1.0))
	return left, right, nil
}

// ChannelPanGain returns the per-channel pan multiplier for mono, stereo, or
// multichannel blocks.
func ChannelPanGain(leftGain, rightGain float64, channel, totalChannels int) float64 {
	if totalChannels <= 1 {
		return 1.0
	}
	if channel%2 == 0 {
		if channel+1 == totalChannels {
			return math.Sqrt2 / 2.0
		}
		return leftGain
	}
	return rightGain
}

// ChannelStrip models a mixer channel strip with gain, mute, solo, polarity
// invert, constant-power pan, target bus, and aux sends.
type ChannelStrip struct {
	initialized    bool
	gainLinear     float64
	mute           bool
	solo           bool
	polarityInvert bool
	pan            float64
	targetBus      int
	sends          []AuxSend
}

// NewChannelStrip constructs a unity-gain, centered ChannelStrip routed to targetBus.
func NewChannelStrip(targetBus int) (*ChannelStrip, error) {
	if targetBus < 0 || targetBus >= MaxBuses {
		return nil, &MixerError{
			Kind:   ErrInvalidRouting,
			Detail: fmt.Sprintf("target_bus %d outside [0, %d)", targetBus, MaxBuses),
		}
	}
	return &ChannelStrip{
		initialized: true,
		gainLinear:  1.0,
		targetBus:   targetBus,
	}, nil
}

// Clone returns a deep copy of the ChannelStrip.
func (s *ChannelStrip) Clone() *ChannelStrip {
	if s == nil {
		return nil
	}
	sendsCopy := make([]AuxSend, len(s.sends))
	copy(sendsCopy, s.sends)
	return &ChannelStrip{
		initialized:    s.initialized,
		gainLinear:     s.gainLinear,
		mute:           s.mute,
		solo:           s.solo,
		polarityInvert: s.polarityInvert,
		pan:            s.pan,
		targetBus:      s.targetBus,
		sends:          sendsCopy,
	}
}

func (s *ChannelStrip) validateActive() error {
	if s == nil {
		return &MixerError{Kind: ErrInvalidRouting, Detail: "nil ChannelStrip"}
	}
	if !s.initialized {
		return &MixerError{Kind: ErrZeroDimension, Field: "channel_strip"}
	}
	return nil
}

// GainLinear returns the current linear fader gain.
func (s *ChannelStrip) GainLinear() float64 {
	if s == nil {
		return 0.0
	}
	return s.gainLinear
}

// IsMuted reports whether the strip is muted.
func (s *ChannelStrip) IsMuted() bool {
	if s == nil {
		return false
	}
	return s.mute
}

// IsSoloed reports whether the strip is soloed.
func (s *ChannelStrip) IsSoloed() bool {
	if s == nil {
		return false
	}
	return s.solo
}

// IsPolarityInverted reports whether phase polarity is inverted.
func (s *ChannelStrip) IsPolarityInverted() bool {
	if s == nil {
		return false
	}
	return s.polarityInvert
}

// Pan returns the current pan position in [-1.0, 1.0].
func (s *ChannelStrip) Pan() float64 {
	if s == nil {
		return 0.0
	}
	return s.pan
}

// TargetBus returns the destination bus index.
func (s *ChannelStrip) TargetBus() int {
	if s == nil {
		return 0
	}
	return s.targetBus
}

// Sends returns a copy of the configured aux sends on this strip.
func (s *ChannelStrip) Sends() []AuxSend {
	if s == nil {
		return nil
	}
	out := make([]AuxSend, len(s.sends))
	copy(out, s.sends)
	return out
}

// SetGainLinear sets linear fader gain in [0.0, MaxGainLinear].
func (s *ChannelStrip) SetGainLinear(gain float64) error {
	if err := s.validateActive(); err != nil {
		return err
	}
	g, err := ValidateGainLinear(gain)
	if err != nil {
		return err
	}
	s.gainLinear = g
	return nil
}

// SetGainDB sets fader gain in dBFS in [MinGainDB, MaxGainDB].
func (s *ChannelStrip) SetGainDB(db float64) error {
	if err := s.validateActive(); err != nil {
		return err
	}
	g, err := DBToLinear(db)
	if err != nil {
		return err
	}
	s.gainLinear = g
	return nil
}

// SetMute sets the mute flag.
func (s *ChannelStrip) SetMute(mute bool) {
	if s != nil && s.initialized {
		s.mute = mute
	}
}

// SetSolo sets the solo flag directly on this strip.
func (s *ChannelStrip) SetSolo(solo bool) {
	if s != nil && s.initialized {
		s.solo = solo
	}
}

// SetPolarityInvert sets the polarity inversion flag.
func (s *ChannelStrip) SetPolarityInvert(invert bool) {
	if s != nil && s.initialized {
		s.polarityInvert = invert
	}
}

// SetPan sets stereo/multichannel pan in [-1.0, 1.0].
func (s *ChannelStrip) SetPan(pan float64) error {
	if err := s.validateActive(); err != nil {
		return err
	}
	p, err := ValidatePan(pan)
	if err != nil {
		return err
	}
	s.pan = p
	return nil
}

// SetTargetBus retargets the strip main output bus within [0, MaxBuses).
func (s *ChannelStrip) SetTargetBus(targetBus int) error {
	if err := s.validateActive(); err != nil {
		return err
	}
	if targetBus < 0 || targetBus >= MaxBuses {
		return &MixerError{
			Kind:   ErrInvalidRouting,
			Detail: fmt.Sprintf("target_bus %d outside [0, %d)", targetBus, MaxBuses),
		}
	}
	s.targetBus = targetBus
	return nil
}

// AddSend attaches a validated AuxSend to this strip, bounded by MaxSends.
func (s *ChannelStrip) AddSend(send AuxSend) error {
	if err := s.validateActive(); err != nil {
		return err
	}
	if len(s.sends) >= MaxSends {
		return &MixerError{
			Kind:   ErrLimitExceeded,
			Limit:  "MAX_SENDS",
			Actual: len(s.sends) + 1,
			Max:    MaxSends,
		}
	}
	clean, err := NewAuxSend(send.BusIndex, send.LevelLinear, send.PreFader)
	if err != nil {
		return err
	}
	s.sends = append(s.sends, clean)
	return nil
}

// IsAudible evaluates whether the strip post-fader path is audible given anySolo.
func (s *ChannelStrip) IsAudible(anySolo bool) bool {
	if s == nil || !s.initialized {
		return false
	}
	if anySolo {
		return s.solo && !s.mute
	}
	return !s.mute
}

// ProcessInto processes input through polarity, gain, mute/solo, and constant-power
// pan atomically into output.
func (s *ChannelStrip) ProcessInto(input *AudioBlock, anySolo bool, output *AudioBlock) error {
	if err := s.validateActive(); err != nil {
		return err
	}
	if err := input.CheckCompatible(output); err != nil {
		return err
	}
	for _, sample := range input.Samples() {
		if _, err := ValidateFinite("sample", sample); err != nil {
			return err
		}
	}

	channels := input.Channels()
	leftGain, rightGain, err := ConstantPowerGains(s.pan)
	if err != nil {
		return err
	}
	polarity := 1.0
	if s.polarityInvert {
		polarity = -1.0
	}
	if !s.IsAudible(anySolo) || s.gainLinear == 0.0 {
		output.Clear()
		return nil
	}

	chGains := make([]float64, channels)
	for ch := 0; ch < channels; ch++ {
		g := polarity * s.gainLinear * ChannelPanGain(leftGain, rightGain, ch, channels)
		if !isFinite64(g) {
			return &MixerError{Kind: ErrNonFiniteOutput}
		}
		chGains[ch] = g
	}

	for ch, g := range chGains {
		src, err := input.Channel(ch)
		if err != nil {
			return err
		}
		for _, sample := range src {
			if !isFinite64(sample * g) {
				return &MixerError{Kind: ErrNonFiniteOutput}
			}
		}
	}

	for ch, g := range chGains {
		src, err := input.Channel(ch)
		if err != nil {
			return err
		}
		dst, err := output.ChannelMut(ch)
		if err != nil {
			return err
		}
		for i, sample := range src {
			dst[i] = flushDenormalUnchecked(sample * g)
		}
	}
	return nil
}
