package dawmixer

import (
	"fmt"
	"math"
)

// Bus represents a routing and processing submix/aux/master bus inside StudioMixer.
type Bus struct {
	gainLinear     float64
	mute           bool
	polarityInvert bool
	pan            float64
	hasParent      bool
	parentBus      int
	sends          []AuxSend
	limiter        *SafetyLimiter
}

func newDefaultBus(hasParent bool, parentBus int) Bus {
	return Bus{
		gainLinear: 1.0,
		hasParent:  hasParent,
		parentBus:  parentBus,
	}
}

func (b Bus) clone() Bus {
	sendsCopy := make([]AuxSend, len(b.sends))
	copy(sendsCopy, b.sends)
	var limCopy *SafetyLimiter
	if b.limiter != nil {
		limCopy = lClone(b.limiter)
	}
	return Bus{
		gainLinear:     b.gainLinear,
		mute:           b.mute,
		polarityInvert: b.polarityInvert,
		pan:            b.pan,
		hasParent:      b.hasParent,
		parentBus:      b.parentBus,
		sends:          sendsCopy,
		limiter:        limCopy,
	}
}

func lClone(l *SafetyLimiter) *SafetyLimiter {
	return l.Clone()
}

// GainLinear returns the bus fader gain.
func (b Bus) GainLinear() float64 { return b.gainLinear }

// IsMuted reports whether the bus is muted.
func (b Bus) IsMuted() bool { return b.mute }

// IsPolarityInverted reports whether bus polarity is inverted.
func (b Bus) IsPolarityInverted() bool { return b.polarityInvert }

// Pan returns the bus pan in [-1.0, 1.0].
func (b Bus) Pan() float64 { return b.pan }

// ParentBus returns (parentBusIndex, true) if routed to a parent, or (0, false) for a root bus.
func (b Bus) ParentBus() (int, bool) {
	if !b.hasParent {
		return 0, false
	}
	return b.parentBus, true
}

// Sends returns a copy of the configured bus-to-bus aux sends.
func (b Bus) Sends() []AuxSend {
	out := make([]AuxSend, len(b.sends))
	copy(out, b.sends)
	return out
}

// Limiter returns a cloned copy of the optional bus SafetyLimiter, or nil.
func (b Bus) Limiter() *SafetyLimiter {
	if b.limiter == nil {
		return nil
	}
	return b.limiter.Clone()
}

// StudioMixer combines ChannelStrips, an acyclic BusGraph (iterative Kahn topological sort),
// and optional per-bus SafetyLimiters. Also exported via the MixerEngine alias.
type StudioMixer struct {
	initialized  bool
	channels     int
	frames       int
	sampleRateHz float64
	buses        []Bus
	strips       []*ChannelStrip
	topoOrder    []int
}

// MixerEngine is an alias for StudioMixer.
type MixerEngine = StudioMixer

// NewStudioMixer constructs a StudioMixer with busCount in [1, MaxBuses].
// Bus 0 is the Master root bus; buses 1..busCount-1 default to parent Bus 0.
func NewStudioMixer(channels, frames int, sampleRateHz float64, busCount int) (*StudioMixer, error) {
	if _, err := CheckedSampleCount(channels, frames); err != nil {
		return nil, err
	}
	sr, err := ValidateSampleRate(sampleRateHz)
	if err != nil {
		return nil, err
	}
	if _, err := ValidateBusCount(busCount); err != nil {
		return nil, err
	}

	buses := make([]Bus, busCount)
	for i := 0; i < busCount; i++ {
		if i == 0 {
			buses[i] = newDefaultBus(false, 0)
		} else {
			buses[i] = newDefaultBus(true, 0)
		}
	}
	order, ok := kahnToposort(buses)
	if !ok {
		return nil, &MixerError{Kind: ErrCycleDetected, Source: 0, Target: 0}
	}

	return &StudioMixer{
		initialized:  true,
		channels:     channels,
		frames:       frames,
		sampleRateHz: sr,
		buses:        buses,
		topoOrder:    order,
	}, nil
}

// NewMixerEngine is an alias constructor for NewStudioMixer.
func NewMixerEngine(channels, frames int, sampleRateHz float64, busCount int) (*MixerEngine, error) {
	return NewStudioMixer(channels, frames, sampleRateHz, busCount)
}

// Channels returns the block channel count.
func (m *StudioMixer) Channels() int {
	if m == nil {
		return 0
	}
	return m.channels
}

// Frames returns the block frame count.
func (m *StudioMixer) Frames() int {
	if m == nil {
		return 0
	}
	return m.frames
}

// SampleRateHz returns the sample rate in Hz.
func (m *StudioMixer) SampleRateHz() float64 {
	if m == nil {
		return 0.0
	}
	return m.sampleRateHz
}

// Buses returns a deep-cloned slice of configured buses.
func (m *StudioMixer) Buses() []Bus {
	if m == nil {
		return nil
	}
	out := make([]Bus, len(m.buses))
	for i, b := range m.buses {
		out[i] = b.clone()
	}
	return out
}

// Strips returns a deep-cloned slice of configured channel strips.
func (m *StudioMixer) Strips() []*ChannelStrip {
	if m == nil {
		return nil
	}
	out := make([]*ChannelStrip, len(m.strips))
	for i, s := range m.strips {
		out[i] = s.Clone()
	}
	return out
}

// TopoOrder returns a copy of the current iterative Kahn topological evaluation order.
func (m *StudioMixer) TopoOrder() []int {
	if m == nil {
		return nil
	}
	out := make([]int, len(m.topoOrder))
	copy(out, m.topoOrder)
	return out
}

// TotalSends returns the total number of aux sends across all strips and buses.
func (m *StudioMixer) TotalSends() int {
	if m == nil {
		return 0
	}
	total := 0
	for _, s := range m.strips {
		if s != nil {
			total += len(s.sends)
		}
	}
	for _, b := range m.buses {
		total += len(b.sends)
	}
	return total
}

// AddStrip adds a validated clone of strip to the mixer.
func (m *StudioMixer) AddStrip(strip *ChannelStrip) (int, error) {
	if m == nil || strip == nil {
		return 0, &MixerError{Kind: ErrInvalidRouting, Detail: "nil mixer or strip"}
	}
	if err := m.validateInitialized(); err != nil {
		return 0, err
	}
	if err := strip.validateActive(); err != nil {
		return 0, err
	}
	if len(m.strips) >= MaxStrips {
		return 0, &MixerError{
			Kind:   ErrLimitExceeded,
			Limit:  "MAX_STRIPS",
			Actual: len(m.strips) + 1,
			Max:    MaxStrips,
		}
	}
	if err := m.validateBusIndex(strip.targetBus); err != nil {
		return 0, err
	}
	for _, send := range strip.sends {
		if err := m.validateBusIndex(send.BusIndex); err != nil {
			return 0, err
		}
	}
	curSends := m.TotalSends()
	if len(strip.sends) > math.MaxInt-curSends {
		return 0, &MixerError{Kind: ErrCheckedOverflow, Field: "total_sends"}
	}
	newTotal := curSends + len(strip.sends)
	if newTotal > MaxSends {
		return 0, &MixerError{
			Kind:   ErrLimitExceeded,
			Limit:  "MAX_SENDS",
			Actual: newTotal,
			Max:    MaxSends,
		}
	}
	idx := len(m.strips)
	m.strips = append(m.strips, strip.Clone())
	return idx, nil
}

// Strip returns a read-only copy of strip stripIdx.
func (m *StudioMixer) Strip(stripIdx int) (*ChannelStrip, error) {
	if err := m.validateMixerStrip(stripIdx); err != nil {
		return nil, err
	}
	return m.strips[stripIdx].Clone(), nil
}

// SetStripGainLinear sets linear gain on strip stripIdx.
func (m *StudioMixer) SetStripGainLinear(stripIdx int, gain float64) error {
	if err := m.validateMixerStrip(stripIdx); err != nil {
		return err
	}
	return m.strips[stripIdx].SetGainLinear(gain)
}

// SetStripGainDB sets dBFS gain on strip stripIdx.
func (m *StudioMixer) SetStripGainDB(stripIdx int, db float64) error {
	if err := m.validateMixerStrip(stripIdx); err != nil {
		return err
	}
	return m.strips[stripIdx].SetGainDB(db)
}

// SetStripMute sets mute on strip stripIdx.
func (m *StudioMixer) SetStripMute(stripIdx int, mute bool) error {
	if err := m.validateMixerStrip(stripIdx); err != nil {
		return err
	}
	m.strips[stripIdx].SetMute(mute)
	return nil
}

// SetStripPolarityInvert sets polarity inversion on strip stripIdx.
func (m *StudioMixer) SetStripPolarityInvert(stripIdx int, invert bool) error {
	if err := m.validateMixerStrip(stripIdx); err != nil {
		return err
	}
	m.strips[stripIdx].SetPolarityInvert(invert)
	return nil
}

// SetStripPan sets constant-power pan on strip stripIdx.
func (m *StudioMixer) SetStripPan(stripIdx int, pan float64) error {
	if err := m.validateMixerStrip(stripIdx); err != nil {
		return err
	}
	return m.strips[stripIdx].SetPan(pan)
}

// SetStripTargetBus retargets strip stripIdx to targetBus.
func (m *StudioMixer) SetStripTargetBus(stripIdx, targetBus int) error {
	if err := m.validateMixerStrip(stripIdx); err != nil {
		return err
	}
	if err := m.validateBusIndex(targetBus); err != nil {
		return err
	}
	return m.strips[stripIdx].SetTargetBus(targetBus)
}

// AddStripSend attaches an AuxSend to strip stripIdx, enforcing MaxSends and busCount.
func (m *StudioMixer) AddStripSend(stripIdx int, send AuxSend) error {
	if err := m.validateMixerStrip(stripIdx); err != nil {
		return err
	}
	if err := m.validateBusIndex(send.BusIndex); err != nil {
		return err
	}
	curSends := m.TotalSends()
	if curSends >= MaxSends {
		return &MixerError{
			Kind:   ErrLimitExceeded,
			Limit:  "MAX_SENDS",
			Actual: curSends + 1,
			Max:    MaxSends,
		}
	}
	return m.strips[stripIdx].AddSend(send)
}

// SetStripSolo toggles solo on stripIdx using SoloExclusive or SoloMulti.
func (m *StudioMixer) SetStripSolo(stripIdx int, solo bool, mode SoloMode) error {
	if err := m.validateMixerStrip(stripIdx); err != nil {
		return err
	}
	if solo && mode == SoloExclusive {
		for _, s := range m.strips {
			s.SetSolo(false)
		}
	}
	m.strips[stripIdx].SetSolo(solo)
	return nil
}

// SetBusGainLinear sets linear gain on bus busIdx.
func (m *StudioMixer) SetBusGainLinear(busIdx int, gain float64) error {
	if err := m.validateMixerBus(busIdx); err != nil {
		return err
	}
	g, err := ValidateGainLinear(gain)
	if err != nil {
		return err
	}
	m.buses[busIdx].gainLinear = g
	return nil
}

// SetBusGainDB sets dBFS gain on bus busIdx.
func (m *StudioMixer) SetBusGainDB(busIdx int, db float64) error {
	if err := m.validateMixerBus(busIdx); err != nil {
		return err
	}
	g, err := DBToLinear(db)
	if err != nil {
		return err
	}
	m.buses[busIdx].gainLinear = g
	return nil
}

// SetBusMute sets mute on bus busIdx.
func (m *StudioMixer) SetBusMute(busIdx int, mute bool) error {
	if err := m.validateMixerBus(busIdx); err != nil {
		return err
	}
	m.buses[busIdx].mute = mute
	return nil
}

// SetBusPolarityInvert sets polarity inversion on bus busIdx.
func (m *StudioMixer) SetBusPolarityInvert(busIdx int, invert bool) error {
	if err := m.validateMixerBus(busIdx); err != nil {
		return err
	}
	m.buses[busIdx].polarityInvert = invert
	return nil
}

// SetBusPan sets unity-center balance pan on bus busIdx.
func (m *StudioMixer) SetBusPan(busIdx int, pan float64) error {
	if err := m.validateMixerBus(busIdx); err != nil {
		return err
	}
	p, err := ValidatePan(pan)
	if err != nil {
		return err
	}
	m.buses[busIdx].pan = p
	return nil
}

// SetBusLimiter attaches or removes (when cfg == nil) a SafetyLimiter on bus busIdx.
func (m *StudioMixer) SetBusLimiter(busIdx int, cfg *SafetyLimiterConfig) error {
	if err := m.validateMixerBus(busIdx); err != nil {
		return err
	}
	if cfg == nil {
		m.buses[busIdx].limiter = nil
		return nil
	}
	lim, err := NewSafetyLimiter(m.channels, m.sampleRateHz, *cfg)
	if err != nil {
		return err
	}
	m.buses[busIdx].limiter = lim
	return nil
}

// SetBusParent sets or clears (when hasParent == false) parentBus for busIdx atomically,
// rejecting any feedback cycle via iterative Kahn topological sort.
func (m *StudioMixer) SetBusParent(busIdx int, hasParent bool, parentBus int) error {
	if err := m.validateMixerBus(busIdx); err != nil {
		return err
	}
	target := busIdx
	if hasParent {
		if err := m.validateBusIndex(parentBus); err != nil {
			return err
		}
		if parentBus == busIdx {
			return &MixerError{Kind: ErrCycleDetected, Source: busIdx, Target: parentBus}
		}
		target = parentBus
	}

	candidate := make([]Bus, len(m.buses))
	for i, b := range m.buses {
		candidate[i] = b.clone()
	}
	candidate[busIdx].hasParent = hasParent
	candidate[busIdx].parentBus = parentBus

	order, ok := kahnToposort(candidate)
	if !ok {
		return &MixerError{Kind: ErrCycleDetected, Source: busIdx, Target: target}
	}
	m.buses = candidate
	m.topoOrder = order
	return nil
}

// AddBusSend adds an aux send from sourceBus to send.BusIndex atomically,
// rejecting capacity overflows and routing cycles.
func (m *StudioMixer) AddBusSend(sourceBus int, send AuxSend) error {
	if err := m.validateInitialized(); err != nil {
		return err
	}
	if err := m.validateBusIndex(sourceBus); err != nil {
		return err
	}
	if err := m.validateBusIndex(send.BusIndex); err != nil {
		return err
	}
	curSends := m.TotalSends()
	if curSends >= MaxSends {
		return &MixerError{
			Kind:   ErrLimitExceeded,
			Limit:  "MAX_SENDS",
			Actual: curSends + 1,
			Max:    MaxSends,
		}
	}
	clean, err := NewAuxSend(send.BusIndex, send.LevelLinear, send.PreFader)
	if err != nil {
		return err
	}
	if sourceBus == clean.BusIndex {
		return &MixerError{Kind: ErrCycleDetected, Source: sourceBus, Target: clean.BusIndex}
	}

	candidate := make([]Bus, len(m.buses))
	for i, b := range m.buses {
		candidate[i] = b.clone()
	}
	candidate[sourceBus].sends = append(candidate[sourceBus].sends, clean)

	order, ok := kahnToposort(candidate)
	if !ok {
		return &MixerError{Kind: ErrCycleDetected, Source: sourceBus, Target: clean.BusIndex}
	}
	m.buses = candidate
	m.topoOrder = order
	return nil
}

// Process renders all strips through the acyclic bus graph and atomically copies
// Master (bus 0) into outMaster.
func (m *StudioMixer) Process(stripInputs []*AudioBlock, outMaster *AudioBlock) error {
	if err := m.validateInitialized(); err != nil {
		return err
	}
	if err := m.validateBlockGeometry(outMaster); err != nil {
		return err
	}
	busBlocks, err := m.ProcessWithBusOutputs(stripInputs)
	if err != nil {
		return err
	}
	return outMaster.CopyFrom(busBlocks[0])
}

// ProcessWithBusOutputs renders all strips through the acyclic bus graph and
// returns every bus output buffer.
func (m *StudioMixer) ProcessWithBusOutputs(stripInputs []*AudioBlock) ([]*AudioBlock, error) {
	if err := m.validateInitialized(); err != nil {
		return nil, err
	}
	if totalSends := m.TotalSends(); totalSends > MaxSends {
		return nil, &MixerError{
			Kind:   ErrLimitExceeded,
			Limit:  "MAX_SENDS",
			Actual: totalSends,
			Max:    MaxSends,
		}
	}
	if len(stripInputs) != len(m.strips) {
		return nil, &MixerError{
			Kind:     ErrDimensionMismatch,
			Expected: fmt.Sprintf("%d strip input blocks", len(m.strips)),
			Got:      fmt.Sprintf("%d strip input blocks", len(stripInputs)),
		}
	}
	for _, blk := range stripInputs {
		if err := m.validateBlockGeometry(blk); err != nil {
			return nil, err
		}
		for _, s := range blk.Samples() {
			if _, err := ValidateFinite("sample", s); err != nil {
				return nil, err
			}
		}
	}

	busCount := len(m.buses)
	busBlocks := make([]*AudioBlock, busCount)
	for i := 0; i < busCount; i++ {
		blk, err := NewAudioBlock(m.channels, m.frames, m.sampleRateHz)
		if err != nil {
			return nil, err
		}
		busBlocks[i] = blk
	}

	anySolo := false
	for _, s := range m.strips {
		if s.IsSoloed() {
			anySolo = true
			break
		}
	}

	scratch, err := NewAudioBlock(m.channels, m.frames, m.sampleRateHz)
	if err != nil {
		return nil, err
	}

	for i, strip := range m.strips {
		input := stripInputs[i]
		if err := m.validateBusIndex(strip.TargetBus()); err != nil {
			return nil, err
		}
		sends := strip.Sends()
		hasPre := false
		for _, send := range sends {
			if err := m.validateBusIndex(send.BusIndex); err != nil {
				return nil, err
			}
			if send.PreFader {
				hasPre = true
			}
		}

		if hasPre {
			pol := 1.0
			if strip.IsPolarityInverted() {
				pol = -1.0
			}
			scratch.Clear()
			if err := scratch.AccumulateFrom(input, pol); err != nil {
				return nil, err
			}
			for _, send := range sends {
				if send.PreFader && send.LevelLinear > 0.0 {
					if err := busBlocks[send.BusIndex].AccumulateFrom(scratch, send.LevelLinear); err != nil {
						return nil, err
					}
				}
			}
		}

		if err := strip.ProcessInto(input, anySolo, scratch); err != nil {
			return nil, err
		}
		if err := busBlocks[strip.TargetBus()].AccumulateFrom(scratch, 1.0); err != nil {
			return nil, err
		}
		for _, send := range sends {
			if !send.PreFader && send.LevelLinear > 0.0 {
				if err := busBlocks[send.BusIndex].AccumulateFrom(scratch, send.LevelLinear); err != nil {
					return nil, err
				}
			}
		}
	}

	busLimiters := make([]*SafetyLimiter, busCount)
	for i, b := range m.buses {
		if b.limiter != nil {
			busLimiters[i] = b.limiter.Clone()
		}
	}

	for _, u := range m.topoOrder {
		bus := m.buses[u]
		hasPre := false
		for _, send := range bus.sends {
			if send.PreFader {
				hasPre = true
				break
			}
		}
		if hasPre {
			pol := 1.0
			if bus.polarityInvert {
				pol = -1.0
			}
			scratch.Clear()
			if err := scratch.AccumulateFrom(busBlocks[u], pol); err != nil {
				return nil, err
			}
			for _, send := range bus.sends {
				if send.PreFader && send.LevelLinear > 0.0 {
					if err := busBlocks[send.BusIndex].AccumulateFrom(scratch, send.LevelLinear); err != nil {
						return nil, err
					}
				}
			}
		}

		if err := applyBusStage(bus, busBlocks[u], scratch); err != nil {
			return nil, err
		}
		if lim := busLimiters[u]; lim != nil {
			if _, err := lim.ProcessBlock(scratch); err != nil {
				return nil, err
			}
		}
		if err := busBlocks[u].CopyFrom(scratch); err != nil {
			return nil, err
		}

		for _, send := range bus.sends {
			if !send.PreFader && send.LevelLinear > 0.0 {
				if err := busBlocks[send.BusIndex].AccumulateFrom(scratch, send.LevelLinear); err != nil {
					return nil, err
				}
			}
		}
		if bus.hasParent {
			if err := busBlocks[bus.parentBus].AccumulateFrom(scratch, 1.0); err != nil {
				return nil, err
			}
		}
	}

	for i := range m.buses {
		m.buses[i].limiter = busLimiters[i]
	}

	return busBlocks, nil
}

func applyBusStage(bus Bus, input, output *AudioBlock) error {
	if bus.mute || bus.gainLinear == 0.0 {
		output.Clear()
		return nil
	}
	channels := input.Channels()
	leftGain, rightGain, err := busBalanceGains(bus.pan)
	if err != nil {
		return err
	}
	polarity := 1.0
	if bus.polarityInvert {
		polarity = -1.0
	}

	chGains := make([]float64, channels)
	for ch := 0; ch < channels; ch++ {
		panMul := 1.0
		if bus.pan != 0.0 {
			panMul = ChannelPanGain(leftGain, rightGain, ch, channels)
		}
		g := polarity * bus.gainLinear * panMul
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
		dst, err := output.ChannelMut(ch)
		if err != nil {
			return err
		}
		for i, s := range src {
			v := s * g
			if !isFinite64(v) {
				return &MixerError{Kind: ErrNonFiniteOutput}
			}
			dst[i] = flushDenormalUnchecked(v)
		}
	}
	return nil
}

func (m *StudioMixer) validateInitialized() error {
	if m == nil {
		return &MixerError{Kind: ErrInvalidRouting, Detail: "nil mixer"}
	}
	if !m.initialized {
		return &MixerError{Kind: ErrZeroDimension, Field: "mixer"}
	}
	return nil
}

func (m *StudioMixer) validateMixerBus(busIdx int) error {
	if err := m.validateInitialized(); err != nil {
		return err
	}
	return m.validateBusIndex(busIdx)
}

func (m *StudioMixer) validateMixerStrip(stripIdx int) error {
	if err := m.validateInitialized(); err != nil {
		return err
	}
	return m.validateStripIndex(stripIdx)
}

func (m *StudioMixer) validateBusIndex(busIdx int) error {
	if busIdx < 0 || busIdx >= len(m.buses) {
		return &MixerError{
			Kind:   ErrInvalidRouting,
			Detail: fmt.Sprintf("bus index %d outside [0, %d)", busIdx, len(m.buses)),
		}
	}
	return nil
}

func (m *StudioMixer) validateStripIndex(stripIdx int) error {
	if stripIdx < 0 || stripIdx >= len(m.strips) {
		return &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "strip_idx",
			Detail: fmt.Sprintf("strip %d outside [0, %d)", stripIdx, len(m.strips)),
		}
	}
	return nil
}

func (m *StudioMixer) validateBlockGeometry(block *AudioBlock) error {
	if block == nil {
		return &MixerError{Kind: ErrDimensionMismatch, Expected: "non-nil block", Got: "nil"}
	}
	if err := block.validateInitialized("block"); err != nil {
		return err
	}
	if block.Channels() != m.channels || block.Frames() != m.frames {
		return &MixerError{
			Kind:     ErrDimensionMismatch,
			Expected: fmt.Sprintf("%dch x %dfr", m.channels, m.frames),
			Got:      fmt.Sprintf("%dch x %dfr", block.Channels(), block.Frames()),
		}
	}
	if math.Abs(block.SampleRateHz()-m.sampleRateHz) > f64Epsilon {
		return &MixerError{
			Kind:     ErrDimensionMismatch,
			Expected: fmt.Sprintf("%g Hz", m.sampleRateHz),
			Got:      fmt.Sprintf("%g Hz", block.SampleRateHz()),
		}
	}
	return nil
}

// kahnToposort runs iterative Kahn topological sorting over bus parent and send edges.
func kahnToposort(buses []Bus) ([]int, bool) {
	n := len(buses)
	inDegree := make([]int, n)
	outgoing := make([][]int, n)

	for src, bus := range buses {
		if bus.hasParent {
			parent := bus.parentBus
			if parent < 0 || parent >= n || parent == src {
				return nil, false
			}
			outgoing[src] = append(outgoing[src], parent)
			inDegree[parent]++
		}
		for _, send := range bus.sends {
			dst := send.BusIndex
			if dst < 0 || dst >= n || dst == src {
				return nil, false
			}
			outgoing[src] = append(outgoing[src], dst)
			inDegree[dst]++
		}
	}

	queue := make([]int, 0, n)
	for node, deg := range inDegree {
		if deg == 0 {
			queue = append(queue, node)
		}
	}

	order := make([]int, 0, n)
	for head := 0; head < len(queue); head++ {
		u := queue[head]
		order = append(order, u)
		for _, v := range outgoing[u] {
			inDegree[v]--
			if inDegree[v] == 0 {
				queue = append(queue, v)
			}
		}
	}

	if len(order) != n {
		return nil, false
	}
	return order, true
}

func busBalanceGains(pan float64) (float64, float64, error) {
	p, err := ValidatePan(pan)
	if err != nil {
		return 0, 0, err
	}
	if p == 0.0 {
		return 1.0, 1.0, nil
	}
	if p == -1.0 {
		return 1.0, 0.0, nil
	}
	if p == 1.0 {
		return 0.0, 1.0, nil
	}
	if p < 0.0 {
		right := flushDenormalUnchecked(clamp64(math.Sin((p+1.0)*(math.Pi/2.0)), 0.0, 1.0))
		return 1.0, right, nil
	}
	left := flushDenormalUnchecked(clamp64(math.Cos(p*(math.Pi/2.0)), 0.0, 1.0))
	return left, 1.0, nil
}
