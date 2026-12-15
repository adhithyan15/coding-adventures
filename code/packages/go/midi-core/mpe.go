package midicore

import (
	"fmt"
	"math"
)

// MIDI Polyphonic Expression (MPE) configuration, per-note state, and
// microtonal glide helpers (DAW03).
//
// MPE partitions the 16 MIDI channels into a Lower Zone (master channel 0,
// member channels 1..=memberCount) and/or an Upper Zone (master channel 15,
// member channels (15-memberCount)..=14). Each active note receives its own
// member channel so per-note 14-bit pitch-bend, CC74 slide/timbre, and
// channel pressure can evolve independently — essential for Indian meend and
// gamaka microtonal trajectories.

// MpeZoneKind selects the Lower or Upper MPE zone side.
type MpeZoneKind uint8

const (
	// MpeZoneLower uses master channel 0 and member channels 1..=memberChannels.
	MpeZoneLower MpeZoneKind = iota
	// MpeZoneUpper uses master channel 15 and member channels (15-memberChannels)..=14.
	MpeZoneUpper
)

// MpeZoneConfig configures one MPE Zone (Lower or Upper).
type MpeZoneConfig struct {
	Kind                            MpeZoneKind
	MemberChannels                  uint8
	MemberPitchBendRangeSemitones   uint8
	MasterPitchBendRangeSemitones   uint8
}

// NewMpeZoneConfig constructs an MpeZoneConfig with default MPE pitch-bend ranges (+-48 member, +-2 master).
func NewMpeZoneConfig(kind MpeZoneKind, memberChannels uint8) (MpeZoneConfig, error) {
	if kind != MpeZoneLower && kind != MpeZoneUpper {
		return MpeZoneConfig{}, errInvalidParameter("kind", fmt.Sprintf("unknown MpeZoneKind %d", kind))
	}
	if memberChannels > 15 {
		return MpeZoneConfig{}, errInvalidParameter("member_channels", fmt.Sprintf("MPE zone member_channels %d out of 0..=15", memberChannels))
	}
	return MpeZoneConfig{
		Kind:                          kind,
		MemberChannels:                memberChannels,
		MemberPitchBendRangeSemitones: DefaultMPEBendRangeSemitones,
		MasterPitchBendRangeSemitones: 2,
	}, nil
}

// WithBendRanges returns a copy with custom member and master pitch-bend ranges in semitones (0..=96).
func (z MpeZoneConfig) WithBendRanges(memberSemitones, masterSemitones uint8) (MpeZoneConfig, error) {
	if z.Kind != MpeZoneLower && z.Kind != MpeZoneUpper {
		return MpeZoneConfig{}, errInvalidParameter("kind", fmt.Sprintf("unknown MpeZoneKind %d", z.Kind))
	}
	if z.MemberChannels > 15 {
		return MpeZoneConfig{}, errInvalidParameter("member_channels", fmt.Sprintf("MPE zone member_channels %d out of 0..=15", z.MemberChannels))
	}
	if _, err := ValidateBendRange(memberSemitones); err != nil {
		return MpeZoneConfig{}, err
	}
	if _, err := ValidateBendRange(masterSemitones); err != nil {
		return MpeZoneConfig{}, err
	}
	z.MemberPitchBendRangeSemitones = memberSemitones
	z.MasterPitchBendRangeSemitones = masterSemitones
	return z, nil
}

// MasterChannel returns the 0-based master channel (0 for Lower, 15 for Upper).
func (z MpeZoneConfig) MasterChannel() uint8 {
	if z.Kind == MpeZoneUpper {
		return 15
	}
	return 0
}

// ContainsMember reports whether 0-based channel is an active member channel of this zone.
func (z MpeZoneConfig) ContainsMember(channel uint8) bool {
	if z.MemberChannels == 0 || z.MemberChannels > 15 || channel > 15 {
		return false
	}
	switch z.Kind {
	case MpeZoneLower:
		return channel >= 1 && channel <= z.MemberChannels
	case MpeZoneUpper:
		low := 15 - z.MemberChannels
		return channel >= low && channel <= 14
	default:
		return false
	}
}

// MpeConfiguration holds a validated non-overlapping Lower/Upper MPE zone pair.
type MpeConfiguration struct {
	Lower *MpeZoneConfig
	Upper *MpeZoneConfig
}

func validateZoneEntry(z MpeZoneConfig, expectedKind MpeZoneKind, field string) error {
	if z.Kind != expectedKind {
		if expectedKind == MpeZoneLower {
			return errInvalidParameter(field, "lower zone must have MpeZoneLower")
		}
		return errInvalidParameter(field, "upper zone must have MpeZoneUpper")
	}
	if _, err := ValidateBendRange(z.MemberPitchBendRangeSemitones); err != nil {
		return err
	}
	if _, err := ValidateBendRange(z.MasterPitchBendRangeSemitones); err != nil {
		return err
	}
	if z.MemberChannels > 15 {
		return errInvalidParameter("member_channels", fmt.Sprintf("%s member_channels %d > 15", field, z.MemberChannels))
	}
	return nil
}

// NewMpeConfiguration constructs and validates a non-overlapping MpeConfiguration.
// Zones with MemberChannels == 0 are normalized to nil, matching the Rust contract.
func NewMpeConfiguration(lower, upper *MpeZoneConfig) (MpeConfiguration, error) {
	var lCount, uCount uint8
	var outLower, outUpper *MpeZoneConfig
	if lower != nil {
		if err := validateZoneEntry(*lower, MpeZoneLower, "lower"); err != nil {
			return MpeConfiguration{}, err
		}
		lCount = lower.MemberChannels
		if lCount > 0 {
			cp := *lower
			outLower = &cp
		}
	}
	if upper != nil {
		if err := validateZoneEntry(*upper, MpeZoneUpper, "upper"); err != nil {
			return MpeConfiguration{}, err
		}
		uCount = upper.MemberChannels
		if uCount > 0 {
			cp := *upper
			outUpper = &cp
		}
	}
	if lCount > 0 && uCount > 0 && uint16(lCount)+uint16(uCount) > 14 {
		return MpeConfiguration{}, errInvalidParameter(
			"mpe_zones",
			fmt.Sprintf("overlapping MPE zones: lower (%d) + upper (%d) exceeds 14 shared channels", lCount, uCount),
		)
	}
	return MpeConfiguration{Lower: outLower, Upper: outUpper}, nil
}

// DefaultLower15MpeConfiguration returns the standard single-zone MPE Lower
// configuration with 15 member channels (channels 1..=15).
func DefaultLower15MpeConfiguration() MpeConfiguration {
	lower := MpeZoneConfig{
		Kind:                          MpeZoneLower,
		MemberChannels:                15,
		MemberPitchBendRangeSemitones: DefaultMPEBendRangeSemitones,
		MasterPitchBendRangeSemitones: 2,
	}
	return MpeConfiguration{Lower: &lower}
}

// Clone returns an independent deep copy of MpeConfiguration.
func (c MpeConfiguration) Clone() MpeConfiguration {
	var out MpeConfiguration
	if c.Lower != nil {
		cp := *c.Lower
		out.Lower = &cp
	}
	if c.Upper != nil {
		cp := *c.Upper
		out.Upper = &cp
	}
	return out
}

// Validate checks that Lower/Upper MPE zone fields and overlap bounds are valid.
func (c MpeConfiguration) Validate() error {
	var lCount, uCount uint8
	if c.Lower != nil {
		if err := validateZoneEntry(*c.Lower, MpeZoneLower, "lower"); err != nil {
			return err
		}
		lCount = c.Lower.MemberChannels
	}
	if c.Upper != nil {
		if err := validateZoneEntry(*c.Upper, MpeZoneUpper, "upper"); err != nil {
			return err
		}
		uCount = c.Upper.MemberChannels
	}
	if lCount > 0 && uCount > 0 && uint16(lCount)+uint16(uCount) > 14 {
		return errInvalidParameter(
			"mpe_zones",
			fmt.Sprintf("overlapping MPE zones: lower (%d) + upper (%d) exceeds 14 shared channels", lCount, uCount),
		)
	}
	return nil
}

// BendRangeForChannel looks up the effective pitch-bend range (in semitones) for 0-based channel.
func (c MpeConfiguration) BendRangeForChannel(channel uint8) (uint8, error) {
	if _, err := ValidateChannel(channel); err != nil {
		return 0, err
	}
	if err := c.Validate(); err != nil {
		return 0, err
	}
	if c.Lower != nil {
		if channel == 0 {
			return c.Lower.MasterPitchBendRangeSemitones, nil
		}
		if c.Lower.ContainsMember(channel) {
			return c.Lower.MemberPitchBendRangeSemitones, nil
		}
	}
	if c.Upper != nil {
		if channel == 15 {
			return c.Upper.MasterPitchBendRangeSemitones, nil
		}
		if c.Upper.ContainsMember(channel) {
			return c.Upper.MemberPitchBendRangeSemitones, nil
		}
	}
	return 2, nil
}

// EncodeMCMMessages encodes an MPE Configuration Message (RPN 0x0006) sequence for a zone.
func EncodeMCMMessages(zone MpeZoneConfig) ([]ChannelMessage, error) {
	if zone.Kind != MpeZoneLower && zone.Kind != MpeZoneUpper {
		return nil, errInvalidParameter("kind", fmt.Sprintf("unknown MpeZoneKind %d", zone.Kind))
	}
	if zone.MemberChannels > 15 {
		return nil, errInvalidParameter("member_channels", fmt.Sprintf("member_channels %d out of 0..=15", zone.MemberChannels))
	}
	ch := zone.MasterChannel()
	return []ChannelMessage{
		NewControlChange(ch, 101, 0),
		NewControlChange(ch, 100, 6),
		NewControlChange(ch, 6, zone.MemberChannels),
	}, nil
}

// ValidateBendRange validates an MPE pitch-bend range in semitones (0..=96).
func ValidateBendRange(semitones uint8) (uint8, error) {
	if semitones > MaxMPEBendRangeSemitones {
		return 0, errInvalidParameter(
			"bend_range_semitones",
			fmt.Sprintf("pitch bend range %d exceeds maximum %d semitones", semitones, MaxMPEBendRangeSemitones),
		)
	}
	return semitones, nil
}

// Millicents is a validated MPE pitch-bend offset in millicents (1/1000 cent, 100,000 per semitone).
type Millicents struct {
	CentsX1000 int64
}

// MpePitchBendCentsX1000 performs exact integer conversion from 14-bit pitch-bend
// to millicents (1/1000 cent, i.e., 100,000 per semitone).
// Computes ((bend14 - 8192) * bendRangeSemitones * 100_000) / 8192 in int64.
// Rejects bend14 > 16383 or bendRangeSemitones > 96 (CWE-20).
func MpePitchBendCentsX1000(bend14 uint16, bendRangeSemitones uint8) (int64, error) {
	if bend14 > PitchBendMax {
		return 0, errInvalidParameter("bend_14", fmt.Sprintf("14-bit pitch bend %d out of 0..=%d", bend14, PitchBendMax))
	}
	if _, err := ValidateBendRange(bendRangeSemitones); err != nil {
		return 0, err
	}
	centered := int64(bend14) - int64(PitchBendCenter)
	scaled := centered * int64(bendRangeSemitones) * 100_000
	return scaled / int64(PitchBendCenter), nil
}

// MpePitchBendMillicents is the checked wrapper returning Millicents (Warrant-bound composite).
func MpePitchBendMillicents(bend14 uint16, bendRangeSemitones uint8) (Millicents, error) {
	v, err := MpePitchBendCentsX1000(bend14, bendRangeSemitones)
	if err != nil {
		return Millicents{}, err
	}
	return Millicents{CentsX1000: v}, nil
}

// MpePitchBendSemitones converts a 14-bit pitch-bend value and semitone range into a finite semitone offset.
func MpePitchBendSemitones(bend14 uint16, bendRangeSemitones uint8) (float64, error) {
	mc, err := MpePitchBendCentsX1000(bend14, bendRangeSemitones)
	if err != nil {
		return 0, err
	}
	return float64(mc) / 100_000.0, nil
}

// MpeNoteFrequencyHz converts MIDI note (0..=127), 14-bit pitch-bend (0..=16383),
// bend range (0..=96), and finite positive a4Hz reference tuning into a finite frequency in Hertz.
func MpeNoteFrequencyHz(note uint8, bend14 uint16, bendRangeSemitones uint8, a4Hz float64) (float64, error) {
	if note > 127 {
		return 0, errInvalidParameter("note", fmt.Sprintf("MIDI note %d out of 0..=127", note))
	}
	if !isFinite(a4Hz) || a4Hz < 1.0e-30 || a4Hz > 100_000.0 {
		return 0, errInvalidParameter("a4_hz", fmt.Sprintf("reference frequency a4_hz must be finite in [1e-30, 100000], got %g", a4Hz))
	}
	bendSemis, err := MpePitchBendSemitones(bend14, bendRangeSemitones)
	if err != nil {
		return 0, err
	}
	totalSemitones := (float64(note) - 69.0) + bendSemis
	freq := a4Hz * math.Pow(2.0, totalSemitones/12.0)
	if !isFinite(freq) || freq < 1.0e-30 {
		return 0, errInvalidParameter("frequency", "computed MPE note frequency was non-finite or subnormal")
	}
	return freq, nil
}

// SemitonesToPitchBend14 quantizes a finite semitone offset into a clamped 14-bit MIDI pitch-bend value (0..=16383).
func SemitonesToPitchBend14(semitonesOffset float64, bendRangeSemitones uint8) (uint16, error) {
	if !isFinite(semitonesOffset) {
		return 0, errInvalidParameter("semitones_offset", "pitch bend semitones offset must be finite")
	}
	if bendRangeSemitones == 0 || bendRangeSemitones > MaxMPEBendRangeSemitones {
		return 0, errInvalidParameter(
			"bend_range_semitones",
			fmt.Sprintf("bend_range_semitones %d must be in 1..=%d", bendRangeSemitones, MaxMPEBendRangeSemitones),
		)
	}
	norm := semitonesOffset / float64(bendRangeSemitones)
	if norm < -1.0 {
		norm = -1.0
	} else if norm > 1.0 {
		norm = 1.0
	}
	raw := math.Round(float64(PitchBendCenter) + norm*float64(PitchBendCenter))
	if raw <= 0.0 {
		return 0, nil
	}
	if raw >= float64(PitchBendMax) {
		return PitchBendMax, nil
	}
	return uint16(raw), nil
}

// EncodeMeendGlide generates a discrete MPE pitch-bend trajectory between two
// semitone offsets for Indian meend / gamaka slides.
func EncodeMeendGlide(
	channel uint8,
	startSemitones float64,
	endSemitones float64,
	bendRangeSemitones uint8,
	steps int,
	stepDeltaTicks uint32,
) ([]MidiEvent, error) {
	if _, err := ValidateChannel(channel); err != nil {
		return nil, err
	}
	if !isFinite(startSemitones) || !isFinite(endSemitones) {
		return nil, errInvalidParameter("semitones", "meend endpoints must be finite")
	}
	if steps <= 0 {
		return nil, errInvalidParameter("steps", "steps must be >= 1")
	}
	if steps > MaxEvents {
		return nil, errLimitExceeded("MAX_EVENTS", steps, MaxEvents)
	}
	if stepDeltaTicks > MaxVLQValue {
		return nil, errVLQOverflow(stepDeltaTicks)
	}
	if _, err := SemitonesToPitchBend14(startSemitones, bendRangeSemitones); err != nil {
		return nil, err
	}

	events := make([]MidiEvent, 0, steps)
	denom := 1.0
	if steps > 1 {
		denom = float64(steps - 1)
	}
	for i := range steps {
		var offset float64
		switch {
		case steps == 1 || i+1 == steps:
			offset = endSemitones
		case i == 0:
			offset = startSemitones
		default:
			t := float64(i) / denom
			span := endSemitones - startSemitones
			if isFinite(span) {
				offset = startSemitones + span*t
			} else {
				// Avoid Inf/NaN when endpoints span extreme finite floats.
				offset = (1.0-t)*startSemitones + t*endSemitones
			}
		}
		bend14, err := SemitonesToPitchBend14(offset, bendRangeSemitones)
		if err != nil {
			return nil, err
		}
		delta := stepDeltaTicks
		if i == 0 {
			delta = 0
		}
		ev, err := NewMidiEvent(delta, NewChannelEventKind(NewPitchBend(channel, bend14)))
		if err != nil {
			return nil, err
		}
		events = append(events, ev)
	}
	return events, nil
}

// MpeMemberState tracks per-channel expressive state inside an MpeProcessor.
type MpeMemberState struct {
	Channel     uint8
	Active      bool
	Note        uint8
	Velocity    uint8
	PitchBend14 uint16
	SlideCC74   uint8
	Pressure    uint8
}

func defaultMpeMemberState(channel uint8) MpeMemberState {
	return MpeMemberState{
		Channel:     channel,
		Active:      false,
		Note:        0,
		Velocity:    0,
		PitchBend14: PitchBendCenter,
		SlideCC74:   64,
		Pressure:    0,
	}
}

// MpeProcessor is a stateful MIDI 1.0 + MPE expression processor tracking zone
// configuration, per-channel RPN state, and per-note pitch-bend, CC74 slide, and pressure.
type MpeProcessor struct {
	config      MpeConfiguration
	channels    [16]MpeMemberState
	rpnMSB      [16]uint8
	rpnLSB      [16]uint8
	initialized bool
}

func (p *MpeProcessor) ensureInitialized() {
	if p.initialized {
		return
	}
	for i := range uint8(16) {
		p.channels[i] = defaultMpeMemberState(i)
		p.rpnMSB[i] = 127
		p.rpnLSB[i] = 127
	}
	p.initialized = true
}

// NewMpeProcessor creates a new MpeProcessor with a validated zone configuration.
func NewMpeProcessor(config MpeConfiguration) (*MpeProcessor, error) {
	validated, err := NewMpeConfiguration(config.Lower, config.Upper)
	if err != nil {
		return nil, err
	}
	proc := &MpeProcessor{config: validated}
	proc.ensureInitialized()
	return proc, nil
}

// Config returns a deep copy of the current MpeConfiguration.
func (p *MpeProcessor) Config() MpeConfiguration {
	if p == nil {
		return MpeConfiguration{}
	}
	return p.config.Clone()
}

// ChannelState returns the expressive state for 0-based channel (0..=15).
func (p *MpeProcessor) ChannelState(channel uint8) (MpeMemberState, error) {
	if p == nil {
		return MpeMemberState{}, errInvalidParameter("processor", "MpeProcessor receiver cannot be nil")
	}
	if _, err := ValidateChannel(channel); err != nil {
		return MpeMemberState{}, err
	}
	if !p.initialized {
		return defaultMpeMemberState(channel), nil
	}
	return p.channels[channel], nil
}

// ActiveChannels returns copies of all currently active MPE channel states.
func (p *MpeProcessor) ActiveChannels() []MpeMemberState {
	if p == nil || !p.initialized {
		return nil
	}
	var active []MpeMemberState
	for i := range 16 {
		if p.channels[i].Active {
			active = append(active, p.channels[i])
		}
	}
	return active
}

// ProcessMessage validates and applies a ChannelMessage, updating MPE zones and per-channel expression.
func (p *MpeProcessor) ProcessMessage(msg ChannelMessage) error {
	if p == nil {
		return errInvalidParameter("processor", "MpeProcessor receiver cannot be nil")
	}
	if err := msg.Validate(); err != nil {
		return err
	}
	p.ensureInitialized()
	ch := msg.Channel
	switch msg.Kind {
	case ChannelNoteOn:
		if msg.Velocity == 0 {
			p.channels[ch].Active = false
			p.channels[ch].Velocity = 0
		} else {
			p.channels[ch].Active = true
			p.channels[ch].Note = msg.Note
			p.channels[ch].Velocity = msg.Velocity
		}
	case ChannelNoteOff:
		p.channels[ch].Active = false
		p.channels[ch].Velocity = 0
	case ChannelPitchBend:
		p.channels[ch].PitchBend14 = msg.PitchBend
	case ChannelChannelPressure:
		p.channels[ch].Pressure = msg.Pressure
	case ChannelControlChange:
		switch msg.Controller {
		case 74:
			p.channels[ch].SlideCC74 = msg.Value
		case 98, 99:
			// NRPN selection clears active RPN so subsequent Data Entry (CC 6)
			// cannot mutate MPE configuration or pitch-bend sensitivity.
			p.rpnMSB[ch] = 127
			p.rpnLSB[ch] = 127
		case 101:
			p.rpnMSB[ch] = msg.Value
		case 100:
			p.rpnLSB[ch] = msg.Value
		case 6:
			if err := p.applyRpnDataMSB(ch, msg.Value); err != nil {
				return err
			}
		case 123:
			// All Notes Off
			p.channels[ch].Active = false
		}
	case ChannelPolyAftertouch, ChannelProgramChange:
		// Validated above; no per-channel MPE state update required.
	}
	return nil
}

func (p *MpeProcessor) applyRpnDataMSB(channel, value uint8) error {
	msb := p.rpnMSB[channel]
	lsb := p.rpnLSB[channel]
	switch {
	case msb == 0 && lsb == 6:
		// RPN 0x0006: MPE Configuration Message on master channel 0 or 15.
		if channel == 0 {
			var nextLower *MpeZoneConfig
			if value > 0 {
				capped := min(value, 15)
				z, err := NewMpeZoneConfig(MpeZoneLower, capped)
				if err != nil {
					return err
				}
				nextLower = &z
			}
			var nextUpper *MpeZoneConfig
			if p.config.Upper != nil {
				cp := *p.config.Upper
				nextUpper = &cp
			}
			if nextLower != nil && nextUpper != nil && uint16(nextLower.MemberChannels)+uint16(nextUpper.MemberChannels) > 14 {
				var avail uint8
				if nextLower.MemberChannels < 14 {
					avail = 14 - nextLower.MemberChannels
				}
				if avail == 0 {
					nextUpper = nil
				} else {
					nextUpper.MemberChannels = avail
				}
			}
			cfg, err := NewMpeConfiguration(nextLower, nextUpper)
			if err != nil {
				return err
			}
			p.config = cfg
		} else if channel == 15 {
			var nextUpper *MpeZoneConfig
			if value > 0 {
				capped := min(value, 15)
				z, err := NewMpeZoneConfig(MpeZoneUpper, capped)
				if err != nil {
					return err
				}
				nextUpper = &z
			}
			var nextLower *MpeZoneConfig
			if p.config.Lower != nil {
				cp := *p.config.Lower
				nextLower = &cp
			}
			if nextLower != nil && nextUpper != nil && uint16(nextLower.MemberChannels)+uint16(nextUpper.MemberChannels) > 14 {
				var avail uint8
				if nextUpper.MemberChannels < 14 {
					avail = 14 - nextUpper.MemberChannels
				}
				if avail == 0 {
					nextLower = nil
				} else {
					nextLower.MemberChannels = avail
				}
			}
			cfg, err := NewMpeConfiguration(nextLower, nextUpper)
			if err != nil {
				return err
			}
			p.config = cfg
		}
	case msb == 0 && lsb == 0:
		// RPN 0x0000: Pitch Bend Sensitivity (semitones).
		clamped := min(value, MaxMPEBendRangeSemitones)
		if p.config.Lower != nil {
			if channel == 0 {
				p.config.Lower.MasterPitchBendRangeSemitones = clamped
			} else if p.config.Lower.ContainsMember(channel) {
				p.config.Lower.MemberPitchBendRangeSemitones = clamped
			}
		}
		if p.config.Upper != nil {
			if channel == 15 {
				p.config.Upper.MasterPitchBendRangeSemitones = clamped
			} else if p.config.Upper.ContainsMember(channel) {
				p.config.Upper.MemberPitchBendRangeSemitones = clamped
			}
		}
	}
	return nil
}
