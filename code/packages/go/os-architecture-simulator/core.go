// Package ossimulator provides the OS-neutral HOS03 event-machine boundary.
// Profiles own policy; Machine owns virtual ordering, JSON isolation, and replay.
package ossimulator

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math"
	"unicode/utf16"
	"unicode/utf8"
)

const (
	SchemaVersion = 1
	MaxJSONDepth  = 64
	MaxJSONNodes  = 100_000
	MaxStringSize = 1_000_000
	MaxTextSize   = 10_000_000
	MaxRunBudget  = 1_000_000
)

// Stimulus is one portable external input. Data must contain JSON values only.
type Stimulus struct {
	Kind string         `json:"kind"`
	Data map[string]any `json:"data"`
}

// Effect is a profile-owned portable event before machine stamps tick/profile.
type Effect struct {
	Kind string         `json:"kind"`
	Data map[string]any `json:"data"`
}

// TraceEvent records one effect at its logical transition.
type TraceEvent struct {
	Tick    uint64         `json:"tick"`
	Profile string         `json:"profile"`
	Kind    string         `json:"kind"`
	Data    map[string]any `json:"data"`
}

// Profile supplies initial JSON state and a deterministic state reducer.
// Transition receives isolated copies; only a fully valid result is committed.
type Profile interface {
	ID() string
	InitialState() any
	Transition(state any, tick uint64, stimulus Stimulus) (nextState any, effects []Effect, err error)
}

// Snapshot stores the replay anchor and any stimuli not yet consumed.
type Snapshot struct {
	SchemaVersion int        `json:"schemaVersion"`
	Profile       string     `json:"profile"`
	Tick          uint64     `json:"tick"`
	State         any        `json:"state"`
	Pending       []Stimulus `json:"pending"`
	History       []Stimulus `json:"history"`
}

// Machine is a deterministic event reducer. It has no wall clock or host I/O.
type Machine struct {
	profile            Profile
	profileID          string
	tick               uint64
	state              any
	stateBudget        jsonBudget
	pending            []Stimulus
	pendingBudgets     []jsonBudget
	pendingNodes       int
	pendingDepthCounts [MaxJSONDepth + 1]int
	history            []Stimulus
	historyNodes       int
	historyMaxDepth    int
	trace              []TraceEvent
}

type jsonBudget struct{ nodes, text, maxDepth int }

func normalizeProfileID(value string) (string, error) {
	if value == "" {
		return "", errors.New("profile ID is required")
	}
	clean, err := normalizeJSON(value, "profile ID", 0, &jsonBudget{})
	if err != nil {
		return "", err
	}
	return clean.(string), nil
}

func NewMachine(profile Profile) (*Machine, error) {
	if profile == nil {
		return nil, errors.New("profile ID is required")
	}
	profileID, err := normalizeProfileID(profile.ID())
	if err != nil {
		return nil, err
	}
	return newMachineWithID(profile, profileID)
}

func newMachineWithID(profile Profile, profileID string) (*Machine, error) {
	stateBudget := jsonBudget{}
	state, err := normalizeJSON(profile.InitialState(), "profile state", 0, &stateBudget)
	if err != nil {
		return nil, err
	}
	if err := validateSnapshotMetrics(profileID, stateBudget, 0, 0, 0, 0); err != nil {
		return nil, fmt.Errorf("initial profile state: %w", err)
	}
	return &Machine{profile: profile, profileID: profileID, state: state, stateBudget: stateBudget, pending: []Stimulus{}, pendingBudgets: []jsonBudget{}, history: []Stimulus{}, trace: []TraceEvent{}}, nil
}

func (m *Machine) Tick() uint64      { return m.tick }
func (m *Machine) ProfileID() string { return m.profileID }

func (m *Machine) State() any {
	state, _ := cloneJSON(m.state, "profile state")
	return state
}

func (m *Machine) Events() []TraceEvent {
	return cloneEvents(m.trace)
}

func (m *Machine) Inject(stimulus Stimulus) error {
	clean, itemBudget, err := normalizeStimulusWithBudget(stimulus)
	if err != nil {
		return err
	}
	if err := validateSnapshotMetrics(m.profileID, m.stateBudget, m.pendingNodes+itemBudget.nodes, m.historyNodes, maxDepth(m.pendingDepthCounts, itemBudget.maxDepth), m.historyMaxDepth); err != nil {
		return fmt.Errorf("injected stimulus exceeds snapshot bounds: %w", err)
	}
	m.pending = append(m.pending, clean)
	m.pendingBudgets = append(m.pendingBudgets, itemBudget)
	m.pendingNodes += itemBudget.nodes
	m.pendingDepthCounts[itemBudget.maxDepth]++
	return nil
}

// Step processes exactly one queued stimulus or synthesized clock.tick.
func (m *Machine) Step() ([]TraceEvent, error) {
	start := len(m.trace)
	if err := m.transitionOnce(nil); err != nil {
		return nil, err
	}
	return cloneEvents(m.trace[start:]), nil
}

// Run executes a finite transition budget; previous successful transitions
// remain committed if a later transition in the same budget returns an error.
func (m *Machine) Run(budget int) ([]TraceEvent, error) {
	if budget < 0 || budget > MaxRunBudget {
		return nil, fmt.Errorf("run budget must be in [0,%d]", MaxRunBudget)
	}
	start := len(m.trace)
	for i := 0; i < budget; i++ {
		if err := m.transitionOnce(nil); err != nil {
			return cloneEvents(m.trace[start:]), err
		}
	}
	return cloneEvents(m.trace[start:]), nil
}

func (m *Machine) Snapshot() Snapshot {
	state, _ := cloneJSON(m.state, "profile state")
	return Snapshot{SchemaVersion: SchemaVersion, Profile: m.profileID, Tick: m.tick, State: state, Pending: cloneStimuli(m.pending), History: cloneStimuli(m.history)}
}

func (m *Machine) Serialize() ([]byte, error) {
	return json.Marshal(m.Snapshot()) // encoding/json sorts map keys for stable snapshots.
}

func Restore(profile Profile, encoded []byte) (*Machine, error) {
	if profile == nil {
		return nil, errors.New("profile ID is required")
	}
	profileID, err := normalizeProfileID(profile.ID())
	if err != nil {
		return nil, err
	}
	if err := validateSerializedJSON(encoded); err != nil {
		return nil, fmt.Errorf("snapshot exceeds JSON bounds: %w", err)
	}
	var snapshot Snapshot
	if err := json.Unmarshal(encoded, &snapshot); err != nil {
		return nil, fmt.Errorf("decode snapshot: %w", err)
	}
	if snapshot.SchemaVersion != SchemaVersion || snapshot.Profile != profileID {
		return nil, errors.New("snapshot schema or profile mismatch")
	}
	if snapshot.Pending == nil || snapshot.History == nil {
		return nil, errors.New("snapshot arrays are required")
	}
	machine, err := newMachineWithID(profile, profileID)
	if err != nil {
		return nil, err
	}
	for _, stimulus := range snapshot.History {
		if err := machine.transitionOnce(&stimulus); err != nil {
			return nil, fmt.Errorf("replay snapshot history: %w", err)
		}
	}
	if machine.tick != snapshot.Tick {
		return nil, errors.New("snapshot tick does not match history")
	}
	stateBudget := jsonBudget{}
	state, err := normalizeJSON(snapshot.State, "snapshot state", 0, &stateBudget)
	if err != nil {
		return nil, err
	}
	want, _ := json.Marshal(state)
	got, _ := json.Marshal(machine.state)
	if !bytes.Equal(want, got) {
		return nil, errors.New("snapshot state does not match replayed history")
	}
	for _, stimulus := range snapshot.Pending {
		if err := machine.Inject(stimulus); err != nil {
			return nil, err
		}
	}
	return machine, nil
}

func Replay(profile Profile, history []Stimulus) (*Machine, error) {
	machine, err := NewMachine(profile)
	if err != nil {
		return nil, err
	}
	for _, stimulus := range history {
		clean, err := normalizeStimulus(stimulus)
		if err != nil {
			return nil, err
		}
		if err := machine.transitionOnce(&clean); err != nil {
			return nil, err
		}
	}
	return machine, nil
}

func (m *Machine) transitionOnce(explicit *Stimulus) error {
	if m.tick == math.MaxUint64 {
		return errors.New("logical tick limit reached")
	}
	var stimulus Stimulus
	consume := false
	if explicit != nil {
		stimulus = *explicit
	} else if len(m.pending) > 0 {
		stimulus, consume = m.pending[0], true
	} else {
		stimulus = Stimulus{Kind: "clock.tick", Data: map[string]any{}}
	}
	cleanInput, inputBudget, err := normalizeStimulusWithBudget(stimulus)
	if err != nil {
		return err
	}
	stateCopy, err := cloneJSON(m.state, "profile state")
	if err != nil {
		return err
	}
	inputCopy, err := normalizeStimulus(cleanInput)
	if err != nil {
		return err
	}
	next, effects, err := m.profile.Transition(stateCopy, m.tick+1, inputCopy)
	if err != nil {
		return fmt.Errorf("profile transition: %w", err)
	}
	nextBudget := jsonBudget{}
	next, err = normalizeJSON(next, "profile state", 0, &nextBudget)
	if err != nil {
		return err
	}
	newEvents := make([]TraceEvent, 0, len(effects))
	for _, effect := range effects {
		if effect.Kind == "" {
			return errors.New("effect kind is required")
		}
		budget := &jsonBudget{}
		kindValue, err := normalizeJSON(effect.Kind, "effect kind", 0, budget)
		if err != nil {
			return err
		}
		data, err := normalizeRecordWithBudget(effect.Data, "effect data", budget)
		if err != nil {
			return err
		}
		newEvents = append(newEvents, TraceEvent{Tick: m.tick + 1, Profile: m.profileID, Kind: kindValue.(string), Data: data})
	}
	prospectivePendingNodes := m.pendingNodes
	prospectivePendingDepthCounts := m.pendingDepthCounts
	if consume {
		prospectivePendingNodes -= m.pendingBudgets[0].nodes
		prospectivePendingDepthCounts[m.pendingBudgets[0].maxDepth]--
	}
	prospectiveHistoryMaxDepth := m.historyMaxDepth
	if inputBudget.maxDepth > prospectiveHistoryMaxDepth {
		prospectiveHistoryMaxDepth = inputBudget.maxDepth
	}
	if err := validateSnapshotMetrics(m.profileID, nextBudget, prospectivePendingNodes, m.historyNodes+inputBudget.nodes, maxDepth(prospectivePendingDepthCounts, -1), prospectiveHistoryMaxDepth); err != nil {
		return fmt.Errorf("transition exceeds snapshot bounds: %w", err)
	}
	if consume {
		m.pending = m.pending[1:]
		m.pendingBudgets = m.pendingBudgets[1:]
		m.pendingNodes = prospectivePendingNodes
		m.pendingDepthCounts = prospectivePendingDepthCounts
	}
	m.tick++
	m.state = next
	m.stateBudget = nextBudget
	m.history = append(m.history, cleanInput)
	m.historyNodes += inputBudget.nodes
	m.historyMaxDepth = prospectiveHistoryMaxDepth
	m.trace = append(m.trace, newEvents...)
	return nil
}

func normalizeStimulus(input Stimulus) (Stimulus, error) {
	clean, _, err := normalizeStimulusWithBudget(input)
	return clean, err
}

func normalizeStimulusWithBudget(input Stimulus) (Stimulus, jsonBudget, error) {
	if input.Kind == "" {
		return Stimulus{}, jsonBudget{}, errors.New("stimulus kind is required")
	}
	budget := &jsonBudget{}
	// A stimulus is an object in snapshots, with kind and data as child values.
	budget.nodes++
	budget.maxDepth = 0
	kindValue, err := normalizeJSON(input.Kind, "stimulus kind", 1, budget)
	if err != nil {
		return Stimulus{}, *budget, err
	}
	data, err := normalizeRecordAtDepth(input.Data, "stimulus data", 1, budget)
	if err != nil {
		return Stimulus{}, *budget, err
	}
	return Stimulus{Kind: kindValue.(string), Data: data}, *budget, nil
}

func normalizeRecord(input any, label string) (map[string]any, error) {
	return normalizeRecordWithBudget(input, label, &jsonBudget{})
}

func normalizeRecordWithBudget(input any, label string, budget *jsonBudget) (map[string]any, error) {
	return normalizeRecordAtDepth(input, label, 0, budget)
}

func normalizeRecordAtDepth(input any, label string, depth int, budget *jsonBudget) (map[string]any, error) {
	value, err := normalizeJSON(input, label, depth, budget)
	if err != nil {
		return nil, err
	}
	record, ok := value.(map[string]any)
	if !ok {
		return nil, fmt.Errorf("%s must be a JSON object", label)
	}
	return record, nil
}

// normalizeJSON accepts native JSON-shaped Go values only and creates owned
// copies, so a caller cannot mutate pending stimuli or committed machine state.
func normalizeJSON(value any, label string, depth int, budget *jsonBudget) (any, error) {
	if depth > MaxJSONDepth {
		return nil, fmt.Errorf("%s exceeds maximum JSON depth", label)
	}
	if depth > budget.maxDepth {
		budget.maxDepth = depth
	}
	budget.nodes++
	if budget.nodes > MaxJSONNodes {
		return nil, fmt.Errorf("%s exceeds maximum JSON nodes", label)
	}
	switch item := value.(type) {
	case nil, bool:
		return item, nil
	case string:
		if !utf8.ValidString(item) {
			return nil, fmt.Errorf("%s contains invalid UTF-8", label)
		}
		units := utf16Length(item)
		if units > MaxStringSize {
			return nil, fmt.Errorf("%s string exceeds maximum length", label)
		}
		budget.text += units
		if budget.text > MaxTextSize {
			return nil, fmt.Errorf("%s exceeds maximum JSON text", label)
		}
		return item, nil
	case float64:
		if math.IsNaN(item) || math.IsInf(item, 0) {
			return nil, fmt.Errorf("%s numbers must be finite", label)
		}
		if item == 0 {
			return float64(0), nil
		}
		return item, nil
	case float32:
		converted := float64(item)
		if math.IsNaN(converted) || math.IsInf(converted, 0) {
			return nil, fmt.Errorf("%s numbers must be finite", label)
		}
		if converted == 0 {
			return float64(0), nil
		}
		return converted, nil
	case int:
		return float64(item), nil
	case int8:
		return float64(item), nil
	case int16:
		return float64(item), nil
	case int32:
		return float64(item), nil
	case int64:
		return float64(item), nil
	case uint:
		return float64(item), nil
	case uint8:
		return float64(item), nil
	case uint16:
		return float64(item), nil
	case uint32:
		return float64(item), nil
	case uint64:
		return float64(item), nil
	case []any:
		if item == nil {
			return nil, nil
		}
		if len(item) > MaxJSONNodes {
			return nil, fmt.Errorf("%s exceeds maximum JSON nodes", label)
		}
		result := make([]any, len(item))
		for i, child := range item {
			clean, err := normalizeJSON(child, label, depth+1, budget)
			if err != nil {
				return nil, err
			}
			result[i] = clean
		}
		return result, nil
	case map[string]any:
		if item == nil {
			return nil, nil
		}
		if len(item) > MaxJSONNodes {
			return nil, fmt.Errorf("%s exceeds maximum JSON nodes", label)
		}
		result := make(map[string]any, len(item))
		for key, child := range item {
			if !utf8.ValidString(key) {
				return nil, fmt.Errorf("%s contains invalid UTF-8 key", label)
			}
			units := utf16Length(key)
			if units > MaxStringSize {
				return nil, fmt.Errorf("%s key exceeds maximum length", label)
			}
			budget.text += units
			if budget.text > MaxTextSize {
				return nil, fmt.Errorf("%s exceeds maximum JSON text", label)
			}
			clean, err := normalizeJSON(child, label, depth+1, budget)
			if err != nil {
				return nil, err
			}
			result[key] = clean
		}
		return result, nil
	default:
		return nil, fmt.Errorf("%s contains unsupported Go value %T", label, value)
	}
}

// validateSnapshotMetrics checks the exact JSON shape emitted by Snapshot:
// one object root, three scalar metadata values, two array roots, then the
// state and complete stimulus-object trees. The stimulus metrics include
// each stimulus object's root; state metrics include the state root.
func validateSnapshotMetrics(profileID string, state jsonBudget, pendingNodes, historyNodes, pendingMaxDepth, historyMaxDepth int) error {
	if profileID == "" || !utf8.ValidString(profileID) || utf16Length(profileID) > MaxStringSize {
		return errors.New("profile ID exceeds snapshot string bounds")
	}
	if 6+state.nodes+pendingNodes+historyNodes > MaxJSONNodes {
		return fmt.Errorf("complete snapshot exceeds maximum JSON nodes (%d)", MaxJSONNodes)
	}
	if state.maxDepth+1 > MaxJSONDepth || pendingMaxDepth+2 > MaxJSONDepth || historyMaxDepth+2 > MaxJSONDepth {
		return fmt.Errorf("complete snapshot exceeds maximum JSON depth (%d)", MaxJSONDepth)
	}
	return nil
}

func maxDepth(counts [MaxJSONDepth + 1]int, candidate int) int {
	if candidate < 0 || candidate > MaxJSONDepth {
		candidate = 0
	}
	for depth := MaxJSONDepth; depth >= 0; depth-- {
		if counts[depth] > 0 || depth == candidate {
			return depth
		}
	}
	return 0
}

// validateSerializedJSON counts the actual serialized envelope before typed
// decoding, including unknown/duplicate object members. It applies node,
// depth, and per-string limits without imposing an aggregate text limit.
func validateSerializedJSON(encoded []byte) error {
	decoder := json.NewDecoder(bytes.NewReader(encoded))
	decoder.UseNumber()
	budget := jsonBudget{}
	if err := walkSerializedJSON(decoder, 0, &budget); err != nil {
		return err
	}
	if _, err := decoder.Token(); err != io.EOF {
		if err == nil {
			return errors.New("multiple JSON values")
		}
		return err
	}
	return nil
}

func walkSerializedJSON(decoder *json.Decoder, depth int, budget *jsonBudget) error {
	if depth > MaxJSONDepth {
		return fmt.Errorf("snapshot exceeds maximum JSON depth (%d)", MaxJSONDepth)
	}
	token, err := decoder.Token()
	if err != nil {
		return err
	}
	budget.nodes++
	if budget.nodes > MaxJSONNodes {
		return fmt.Errorf("snapshot exceeds maximum JSON nodes (%d)", MaxJSONNodes)
	}
	if text, ok := token.(string); ok {
		if !utf8.ValidString(text) || utf16Length(text) > MaxStringSize {
			return errors.New("snapshot string exceeds JSON bounds")
		}
		return nil
	}
	switch delimiter := token.(type) {
	case json.Delim:
		switch delimiter {
		case '{':
			for decoder.More() {
				keyToken, err := decoder.Token()
				if err != nil {
					return err
				}
				key, ok := keyToken.(string)
				if !ok || !utf8.ValidString(key) || utf16Length(key) > MaxStringSize {
					return errors.New("snapshot key exceeds JSON bounds")
				}
				if err := walkSerializedJSON(decoder, depth+1, budget); err != nil {
					return err
				}
			}
			closing, err := decoder.Token()
			if err != nil || closing != json.Delim('}') {
				return errors.New("invalid snapshot object")
			}
		case '[':
			for decoder.More() {
				if err := walkSerializedJSON(decoder, depth+1, budget); err != nil {
					return err
				}
			}
			closing, err := decoder.Token()
			if err != nil || closing != json.Delim(']') {
				return errors.New("invalid snapshot array")
			}
		default:
			return errors.New("invalid snapshot delimiter")
		}
	}
	return nil
}

// Go strings count bytes; HOS03's portable size limit counts UTF-16 code units.
func utf16Length(text string) int { return len(utf16.Encode([]rune(text))) }

func cloneJSON(value any, label string) (any, error) {
	return normalizeJSON(value, label, 0, &jsonBudget{})
}

func cloneEvents(events []TraceEvent) []TraceEvent {
	result := make([]TraceEvent, len(events))
	for index, event := range events {
		data, _ := normalizeRecord(event.Data, "trace data")
		result[index] = TraceEvent{Tick: event.Tick, Profile: event.Profile, Kind: event.Kind, Data: data}
	}
	return result
}

func cloneStimuli(stimuli []Stimulus) []Stimulus {
	result := make([]Stimulus, len(stimuli))
	for index, stimulus := range stimuli {
		result[index], _ = normalizeStimulus(stimulus)
	}
	return result
}
