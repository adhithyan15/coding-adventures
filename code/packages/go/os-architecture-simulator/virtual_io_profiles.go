package ossimulator

import (
	"fmt"
	"math"
	"sort"
	"strings"
)

const (
	VirtualReadinessID  = "virtual-readiness-v1"
	VirtualCompletionID = "virtual-completion-v1"
	virtualMaxBytes     = uint64(1_048_576)
	virtualMaxDescs     = 32
	virtualMaxRequests  = 128
	virtualMaxEvents    = 16
	virtualMaxDelay     = uint64(1_048_576)
	virtualSafeInteger  = uint64(9_007_199_254_740_991)
)

// VirtualReadinessProfile models level-style readiness over virtual descriptors.
// It has no host descriptors, clocks, or event backend.
type VirtualReadinessProfile struct{}

func (VirtualReadinessProfile) ID() string { return VirtualReadinessID }

func (VirtualReadinessProfile) InitialState() any {
	return map[string]any{"descriptors": []any{}}
}

func (VirtualReadinessProfile) Transition(value any, _ uint64, stimulus Stimulus) (any, []Effect, error) {
	state, err := parseReadinessState(value)
	if err != nil {
		return nil, nil, err
	}
	data := stimulus.Data
	var effects []Effect
	switch stimulus.Kind {
	case "clock.tick":
		if err := virtualExactKeys(data); err != nil {
			return nil, nil, fmt.Errorf("clock.tick: %w", err)
		}
		// The HOS03 machine uses this stimulus when it has no queued input.
		// It advances only the machine's logical tick; virtual I/O time moves
		// only through the profile's explicit clock.advance operation.
	case "descriptor.open":
		if err := virtualExactKeys(data, "id", "interest", "writable"); err != nil {
			return nil, nil, err
		}
		id, err := virtualIdentifier(data["id"], "descriptor id")
		if err != nil {
			return nil, nil, err
		}
		interest, err := parseInterest(data["interest"])
		if err != nil {
			return nil, nil, err
		}
		writable, ok := data["writable"].(bool)
		if !ok {
			return nil, nil, fmt.Errorf("writable must be boolean")
		}
		if state.has(id) {
			effects = virtualReject("descriptor.open", "duplicate-descriptor")
			break
		}
		if len(state.Descriptors) >= virtualMaxDescs {
			effects = virtualReject("descriptor.open", "descriptor-limit")
			break
		}
		state.Descriptors = append(state.Descriptors, readinessDescriptor{
			ID: id, Interest: interest, Writable: writable,
		})
		sort.Slice(state.Descriptors, func(i, j int) bool {
			return state.Descriptors[i].ID < state.Descriptors[j].ID
		})
		effects = []Effect{virtualEffect("descriptor.opened", map[string]any{"id": id})}
	case "readiness.inject":
		if err := virtualExactKeys(data, "id", "bytes"); err != nil {
			return nil, nil, err
		}
		id, err := virtualIdentifier(data["id"], "descriptor id")
		if err != nil {
			return nil, nil, err
		}
		bytes, err := virtualInteger(data["bytes"], "bytes")
		if err != nil {
			return nil, nil, err
		}
		if bytes > virtualMaxBytes {
			return nil, nil, fmt.Errorf("bytes outside profile limit")
		}
		desc := state.find(id)
		if desc == nil {
			effects = virtualReject("readiness.inject", "unknown-descriptor")
			break
		}
		if bytes > virtualMaxBytes || desc.ReadableBytes+bytes > virtualMaxBytes {
			effects = virtualReject("readiness.inject", "byte-limit")
			break
		}
		desc.ReadableBytes += bytes
		effects = []Effect{virtualEffect("readiness.injected", map[string]any{
			"id": id, "bytesAvailable": desc.ReadableBytes,
		})}
	case "readiness.set-writable":
		if err := virtualExactKeys(data, "id", "writable"); err != nil {
			return nil, nil, err
		}
		id, err := virtualIdentifier(data["id"], "descriptor id")
		if err != nil {
			return nil, nil, err
		}
		writable, ok := data["writable"].(bool)
		if !ok {
			return nil, nil, fmt.Errorf("writable must be boolean")
		}
		desc := state.find(id)
		if desc == nil {
			effects = virtualReject("readiness.set-writable", "unknown-descriptor")
			break
		}
		desc.Writable = writable
		effects = []Effect{virtualEffect("readiness.writable-set", map[string]any{
			"id": id, "writable": writable,
		})}
	case "read.consume":
		if err := virtualExactKeys(data, "id", "bytes"); err != nil {
			return nil, nil, err
		}
		id, err := virtualIdentifier(data["id"], "descriptor id")
		if err != nil {
			return nil, nil, err
		}
		bytes, err := virtualInteger(data["bytes"], "bytes")
		if err != nil {
			return nil, nil, err
		}
		if bytes > virtualMaxBytes {
			return nil, nil, fmt.Errorf("bytes outside profile limit")
		}
		desc := state.find(id)
		if desc == nil {
			effects = virtualReject("read.consume", "unknown-descriptor")
			break
		}
		if bytes > desc.ReadableBytes {
			effects = virtualReject("read.consume", "insufficient-readable-bytes")
			break
		}
		desc.ReadableBytes -= bytes
		effects = []Effect{virtualEffect("read.consumed", map[string]any{
			"id": id, "bytes": bytes, "bytesRemaining": desc.ReadableBytes,
		})}
	case "descriptor.close":
		if err := virtualExactKeys(data, "id"); err != nil {
			return nil, nil, err
		}
		id, err := virtualIdentifier(data["id"], "descriptor id")
		if err != nil {
			return nil, nil, err
		}
		index := state.index(id)
		if index < 0 {
			effects = virtualReject("descriptor.close", "unknown-descriptor")
			break
		}
		state.Descriptors = append(state.Descriptors[:index], state.Descriptors[index+1:]...)
		effects = []Effect{virtualEffect("descriptor.closed", map[string]any{"id": id})}
	case "readiness.poll":
		if err := virtualExactKeys(data, "maxEvents"); err != nil {
			return nil, nil, err
		}
		limit, err := virtualInteger(data["maxEvents"], "maxEvents")
		if err != nil {
			return nil, nil, err
		}
		if limit < 1 || limit > virtualMaxEvents {
			effects = virtualReject("readiness.poll", "event-limit")
			break
		}
		for _, desc := range state.Descriptors {
			events := make([]any, 0, 2)
			if desc.readable() {
				events = append(events, "readable")
			}
			if desc.writable() {
				events = append(events, "writable")
			}
			if len(events) == 0 {
				continue
			}
			effects = append(effects, virtualEffect("io.ready", map[string]any{
				"id": desc.ID, "events": events,
			}))
			if len(effects) == int(limit) {
				break
			}
		}
		if len(effects) == 0 {
			effects = []Effect{virtualEffect("io.poll.empty", map[string]any{})}
		}
	default:
		return nil, nil, fmt.Errorf("unknown readiness stimulus kind %q", stimulus.Kind)
	}
	return state.json(), effects, nil
}

type readinessDescriptor struct {
	ID            string
	Interest      []string
	ReadableBytes uint64
	Writable      bool
}

type readinessState struct{ Descriptors []readinessDescriptor }

func parseReadinessState(value any) (readinessState, error) {
	record, err := virtualRecord(value, "readiness state", "descriptors")
	if err != nil {
		return readinessState{}, err
	}
	raw, ok := record["descriptors"].([]any)
	if !ok || len(raw) > virtualMaxDescs {
		return readinessState{}, fmt.Errorf("readiness descriptors must be a bounded array")
	}
	state := readinessState{Descriptors: make([]readinessDescriptor, 0, len(raw))}
	previous := ""
	for _, item := range raw {
		fields, err := virtualRecord(item, "readiness descriptor", "id", "interest", "readableBytes", "writable")
		if err != nil {
			return readinessState{}, err
		}
		id, err := virtualIdentifier(fields["id"], "descriptor id")
		if err != nil || (previous != "" && id <= previous) {
			return readinessState{}, fmt.Errorf("readiness descriptors must be sorted and unique")
		}
		interest, err := parseInterest(fields["interest"])
		if err != nil {
			return readinessState{}, err
		}
		bytes, err := virtualInteger(fields["readableBytes"], "readableBytes")
		if err != nil || bytes > virtualMaxBytes {
			return readinessState{}, fmt.Errorf("readableBytes outside range")
		}
		writable, ok := fields["writable"].(bool)
		if !ok {
			return readinessState{}, fmt.Errorf("writable must be boolean")
		}
		state.Descriptors = append(state.Descriptors, readinessDescriptor{id, interest, bytes, writable})
		previous = id
	}
	return state, nil
}

func (s readinessState) json() map[string]any {
	descriptors := make([]any, len(s.Descriptors))
	for index, desc := range s.Descriptors {
		interest := make([]any, len(desc.Interest))
		for i, item := range desc.Interest {
			interest[i] = item
		}
		descriptors[index] = map[string]any{
			"id": desc.ID, "interest": interest,
			"readableBytes": desc.ReadableBytes, "writable": desc.Writable,
		}
	}
	return map[string]any{"descriptors": descriptors}
}

func (s readinessState) index(id string) int {
	for index := range s.Descriptors {
		if s.Descriptors[index].ID == id {
			return index
		}
	}
	return -1
}

func (s readinessState) find(id string) *readinessDescriptor {
	index := s.index(id)
	if index < 0 {
		return nil
	}
	return &s.Descriptors[index]
}

func (s readinessState) has(id string) bool { return s.index(id) >= 0 }

func (d readinessDescriptor) readable() bool {
	return d.ReadableBytes > 0 && containsString(d.Interest, "read")
}

func (d readinessDescriptor) writable() bool {
	return d.Writable && containsString(d.Interest, "write")
}

// VirtualCompletionProfile models submitted operations and deterministic result
// dequeue. All time is virtual data, not a host clock.
type VirtualCompletionProfile struct{}

func (VirtualCompletionProfile) ID() string { return VirtualCompletionID }

func (VirtualCompletionProfile) InitialState() any {
	return map[string]any{
		"now": uint64(0), "descriptors": []any{}, "issuedRequests": []any{},
		"pending": []any{}, "completions": []any{},
	}
}

func (VirtualCompletionProfile) Transition(value any, _ uint64, stimulus Stimulus) (any, []Effect, error) {
	state, err := parseCompletionState(value)
	if err != nil {
		return nil, nil, err
	}
	data := stimulus.Data
	var effects []Effect
	switch stimulus.Kind {
	case "clock.tick":
		if err := virtualExactKeys(data); err != nil {
			return nil, nil, fmt.Errorf("clock.tick: %w", err)
		}
		// The HOS03 machine uses this stimulus when it has no queued input.
		// It advances only the machine's logical tick; virtual I/O time moves
		// only through the profile's explicit clock.advance operation.
	case "descriptor.open":
		if err := virtualExactKeys(data, "id"); err != nil {
			return nil, nil, err
		}
		id, err := virtualIdentifier(data["id"], "descriptor id")
		if err != nil {
			return nil, nil, err
		}
		if state.hasDescriptor(id) {
			effects = virtualReject("descriptor.open", "duplicate-descriptor")
			break
		}
		if len(state.Descriptors) >= virtualMaxDescs {
			effects = virtualReject("descriptor.open", "descriptor-limit")
			break
		}
		state.Descriptors = append(state.Descriptors, id)
		sort.Strings(state.Descriptors)
		effects = []Effect{virtualEffect("descriptor.opened", map[string]any{"id": id})}
	case "descriptor.close":
		if err := virtualExactKeys(data, "id"); err != nil {
			return nil, nil, err
		}
		id, err := virtualIdentifier(data["id"], "descriptor id")
		if err != nil {
			return nil, nil, err
		}
		index := state.descriptorIndex(id)
		if index < 0 {
			effects = virtualReject("descriptor.close", "unknown-descriptor")
			break
		}
		busy := false
		for _, request := range state.Pending {
			if request.Descriptor == id {
				busy = true
				break
			}
		}
		if busy {
			effects = virtualReject("descriptor.close", "descriptor-busy")
			break
		}
		state.Descriptors = append(state.Descriptors[:index], state.Descriptors[index+1:]...)
		effects = []Effect{virtualEffect("descriptor.closed", map[string]any{"id": id})}
	case "request.submit":
		if err := virtualExactKeys(data, "id", "descriptor", "operation", "delay", "resultBytes"); err != nil {
			return nil, nil, err
		}
		id, err := virtualIdentifier(data["id"], "request id")
		if err != nil {
			return nil, nil, err
		}
		descriptor, err := virtualIdentifier(data["descriptor"], "descriptor id")
		if err != nil {
			return nil, nil, err
		}
		operation, ok := data["operation"].(string)
		if !ok || (operation != "read" && operation != "write") {
			return nil, nil, fmt.Errorf("operation must be read or write")
		}
		delay, err := virtualInteger(data["delay"], "delay")
		if err != nil {
			return nil, nil, err
		}
		resultBytes, err := virtualInteger(data["resultBytes"], "resultBytes")
		if err != nil {
			return nil, nil, err
		}
		if resultBytes > virtualMaxBytes || delay < 1 || delay > virtualMaxDelay {
			return nil, nil, fmt.Errorf("request delay or resultBytes outside profile bounds")
		}
		if state.hasRequestID(id) {
			effects = virtualReject("request.submit", "duplicate-request")
			break
		}
		if !state.hasDescriptor(descriptor) {
			effects = virtualReject("request.submit", "unknown-descriptor")
			break
		}
		if len(state.IssuedRequests) >= virtualMaxRequests {
			effects = virtualReject("request.submit", "request-limit")
			break
		}
		if delay > virtualSafeInteger-state.Now {
			effects = virtualReject("request.submit", "time-overflow")
			break
		}
		record := virtualRequest{id, descriptor, operation, state.Now + delay, resultBytes}
		state.IssuedRequests = append(state.IssuedRequests, id)
		sort.Strings(state.IssuedRequests)
		state.Pending = append(state.Pending, record)
		sortRequests(state.Pending)
		effects = []Effect{virtualEffect("io.request-submitted", record.json())}
	case "request.cancel":
		if err := virtualExactKeys(data, "id"); err != nil {
			return nil, nil, err
		}
		id, err := virtualIdentifier(data["id"], "request id")
		if err != nil {
			return nil, nil, err
		}
		index := requestIndex(state.Pending, id)
		if index < 0 {
			effects = virtualReject("request.cancel", "request-not-pending")
			break
		}
		state.Pending = append(state.Pending[:index], state.Pending[index+1:]...)
		effects = []Effect{virtualEffect("io.request-cancelled", map[string]any{"id": id})}
	case "clock.advance":
		if err := virtualExactKeys(data, "to"); err != nil {
			return nil, nil, err
		}
		to, err := virtualInteger(data["to"], "to")
		if err != nil {
			return nil, nil, err
		}
		if to < state.Now {
			effects = virtualReject("clock.advance", "time-reversal")
			break
		}
		effects = append(effects, virtualEffect("clock.advanced", map[string]any{
			"from": state.Now, "to": to,
		}))
		state.Now = to
		pending := make([]virtualRequest, 0, len(state.Pending))
		for _, request := range state.Pending {
			if request.DueAt <= to {
				state.Completions = append(state.Completions, request)
				effects = append(effects, virtualEffect("io.completion-enqueued", request.json()))
			} else {
				pending = append(pending, request)
			}
		}
		state.Pending = pending
		sortRequests(state.Completions)
	case "completion.dequeue":
		if err := virtualExactKeys(data, "maxItems"); err != nil {
			return nil, nil, err
		}
		limit, err := virtualInteger(data["maxItems"], "maxItems")
		if err != nil {
			return nil, nil, err
		}
		if limit < 1 || limit > virtualMaxEvents {
			effects = virtualReject("completion.dequeue", "completion-limit")
			break
		}
		count := len(state.Completions)
		if count > int(limit) {
			count = int(limit)
		}
		for _, request := range state.Completions[:count] {
			effects = append(effects, virtualEffect("io.completion-dequeued", request.dequeuedJSON()))
		}
		state.Completions = state.Completions[count:]
		if count == 0 {
			effects = []Effect{virtualEffect("io.completion.empty", map[string]any{})}
		}
	default:
		return nil, nil, fmt.Errorf("unknown completion stimulus kind %q", stimulus.Kind)
	}
	return state.json(), effects, nil
}

type completionState struct {
	Now            uint64
	Descriptors    []string
	IssuedRequests []string
	Pending        []virtualRequest
	Completions    []virtualRequest
}

type virtualRequest struct {
	ID          string
	Descriptor  string
	Operation   string
	DueAt       uint64
	ResultBytes uint64
}

func (r virtualRequest) json() map[string]any {
	return map[string]any{
		"id": r.ID, "descriptor": r.Descriptor, "operation": r.Operation,
		"dueAt": r.DueAt, "resultBytes": r.ResultBytes,
	}
}

func (r virtualRequest) dequeuedJSON() map[string]any {
	return map[string]any{
		"id": r.ID, "descriptor": r.Descriptor, "operation": r.Operation,
		"resultBytes": r.ResultBytes,
	}
}

func parseCompletionState(value any) (completionState, error) {
	record, err := virtualRecord(value, "completion state", "now", "descriptors", "issuedRequests", "pending", "completions")
	if err != nil {
		return completionState{}, err
	}
	now, err := virtualInteger(record["now"], "now")
	if err != nil {
		return completionState{}, err
	}
	state := completionState{Now: now}
	state.Descriptors, err = parseCompletionDescriptors(record["descriptors"])
	if err != nil {
		return completionState{}, err
	}
	state.IssuedRequests, err = parseSortedIDs(record["issuedRequests"], "issuedRequests", virtualMaxRequests)
	if err != nil {
		return completionState{}, err
	}
	state.Pending, err = parseRequestArray(record["pending"], "pending")
	if err != nil {
		return completionState{}, err
	}
	state.Completions, err = parseRequestArray(record["completions"], "completions")
	if err != nil {
		return completionState{}, err
	}
	if len(state.Pending) > virtualMaxRequests || len(state.Completions) > virtualMaxRequests {
		return completionState{}, fmt.Errorf("request arrays exceed profile bound")
	}
	issued := make(map[string]bool, len(state.IssuedRequests))
	for _, id := range state.IssuedRequests {
		issued[id] = true
	}
	seen := make(map[string]bool)
	for _, queue := range [][]virtualRequest{state.Pending, state.Completions} {
		if !sort.SliceIsSorted(queue, func(i, j int) bool { return requestLess(queue[i], queue[j]) }) {
			return completionState{}, fmt.Errorf("request records must be sorted")
		}
		for _, item := range queue {
			if !issued[item.ID] || seen[item.ID] {
				return completionState{}, fmt.Errorf("request records must be issued and unique")
			}
			seen[item.ID] = true
		}
	}
	for _, item := range state.Pending {
		if !state.hasDescriptor(item.Descriptor) {
			return completionState{}, fmt.Errorf("pending request descriptor is closed")
		}
		if item.DueAt <= state.Now {
			return completionState{}, fmt.Errorf("due requests must be in the completion queue")
		}
	}
	for _, item := range state.Completions {
		if item.DueAt > state.Now {
			return completionState{}, fmt.Errorf("completion cannot be queued before its deadline")
		}
	}
	return state, nil
}

func (s completionState) json() map[string]any {
	descriptors := make([]any, len(s.Descriptors))
	for index, id := range s.Descriptors {
		descriptors[index] = map[string]any{"id": id}
	}
	issued := make([]any, len(s.IssuedRequests))
	for index, id := range s.IssuedRequests {
		issued[index] = id
	}
	pending := make([]any, len(s.Pending))
	for index, request := range s.Pending {
		pending[index] = request.json()
	}
	completions := make([]any, len(s.Completions))
	for index, request := range s.Completions {
		completions[index] = request.json()
	}
	return map[string]any{
		"now": s.Now, "descriptors": descriptors, "issuedRequests": issued,
		"pending": pending, "completions": completions,
	}
}

func parseCompletionDescriptors(value any) ([]string, error) {
	items, ok := value.([]any)
	if !ok || len(items) > virtualMaxDescs {
		return nil, fmt.Errorf("descriptors must be a bounded array")
	}
	result := make([]string, 0, len(items))
	previous := ""
	for _, item := range items {
		fields, err := virtualRecord(item, "completion descriptor", "id")
		if err != nil {
			return nil, err
		}
		id, err := virtualIdentifier(fields["id"], "descriptor id")
		if err != nil || (previous != "" && id <= previous) {
			return nil, fmt.Errorf("descriptors must be sorted and unique")
		}
		result = append(result, id)
		previous = id
	}
	return result, nil
}

func (s completionState) descriptorIndex(id string) int {
	index := sort.SearchStrings(s.Descriptors, id)
	if index == len(s.Descriptors) || s.Descriptors[index] != id {
		return -1
	}
	return index
}

func (s completionState) hasDescriptor(id string) bool {
	return s.descriptorIndex(id) >= 0
}

func (s completionState) hasRequestID(id string) bool {
	index := sort.SearchStrings(s.IssuedRequests, id)
	return index < len(s.IssuedRequests) && s.IssuedRequests[index] == id
}

func parseSortedIDs(value any, label string, maximum int) ([]string, error) {
	items, ok := value.([]any)
	if !ok || len(items) > maximum {
		return nil, fmt.Errorf("%s must be a bounded array", label)
	}
	result := make([]string, 0, len(items))
	previous := ""
	for _, item := range items {
		id, err := virtualIdentifier(item, label)
		if err != nil || (previous != "" && id <= previous) {
			return nil, fmt.Errorf("%s must be sorted and unique", label)
		}
		result = append(result, id)
		previous = id
	}
	return result, nil
}

func parseRequestArray(value any, label string) ([]virtualRequest, error) {
	items, ok := value.([]any)
	if !ok {
		return nil, fmt.Errorf("%s must be an array", label)
	}
	result := make([]virtualRequest, 0, len(items))
	for _, raw := range items {
		fields, err := virtualRecord(raw, label+" request", "id", "descriptor", "operation", "dueAt", "resultBytes")
		if err != nil {
			return nil, err
		}
		id, err := virtualIdentifier(fields["id"], "request id")
		if err != nil {
			return nil, err
		}
		descriptor, err := virtualIdentifier(fields["descriptor"], "descriptor id")
		if err != nil {
			return nil, err
		}
		operation, ok := fields["operation"].(string)
		if !ok || (operation != "read" && operation != "write") {
			return nil, fmt.Errorf("request operation must be read or write")
		}
		dueAt, err := virtualInteger(fields["dueAt"], "dueAt")
		if err != nil {
			return nil, err
		}
		resultBytes, err := virtualInteger(fields["resultBytes"], "resultBytes")
		if err != nil || resultBytes > virtualMaxBytes {
			return nil, fmt.Errorf("resultBytes outside profile bound")
		}
		result = append(result, virtualRequest{id, descriptor, operation, dueAt, resultBytes})
	}
	return result, nil
}

func sortRequests(requests []virtualRequest) {
	sort.Slice(requests, func(i, j int) bool { return requestLess(requests[i], requests[j]) })
}

func requestLess(left, right virtualRequest) bool {
	if left.DueAt != right.DueAt {
		return left.DueAt < right.DueAt
	}
	return left.ID < right.ID
}

func requestIndex(requests []virtualRequest, id string) int {
	for index := range requests {
		if requests[index].ID == id {
			return index
		}
	}
	return -1
}

func parseInterest(value any) ([]string, error) {
	items, ok := value.([]any)
	if !ok {
		return nil, fmt.Errorf("interest must be an array")
	}
	if len(items) == 1 {
		read, readOK := items[0].(string)
		if readOK && read == "read" {
			return []string{"read"}, nil
		}
		if readOK && read == "write" {
			return []string{"write"}, nil
		}
	}
	if len(items) == 2 {
		first, firstOK := items[0].(string)
		second, secondOK := items[1].(string)
		if firstOK && secondOK && first == "read" && second == "write" {
			return []string{"read", "write"}, nil
		}
	}
	return nil, fmt.Errorf("interest must be read, write, or [read, write]")
}

func virtualExactKeys(record map[string]any, keys ...string) error {
	if len(record) != len(keys) {
		return fmt.Errorf("record fields must be exactly %v", keys)
	}
	for _, key := range keys {
		if _, ok := record[key]; !ok {
			return fmt.Errorf("missing field %q", key)
		}
	}
	return nil
}

func virtualRecord(value any, label string, keys ...string) (map[string]any, error) {
	record, ok := value.(map[string]any)
	if !ok {
		return nil, fmt.Errorf("%s must be an object", label)
	}
	if err := virtualExactKeys(record, keys...); err != nil {
		return nil, fmt.Errorf("%s: %w", label, err)
	}
	return record, nil
}

func virtualIdentifier(value any, label string) (string, error) {
	text, ok := value.(string)
	if !ok || len(text) < 1 || len(text) > 32 {
		return "", fmt.Errorf("%s must be a 1..32 byte ASCII identifier", label)
	}
	for _, char := range []byte(text) {
		if !((char >= 'A' && char <= 'Z') || (char >= 'a' && char <= 'z') ||
			(char >= '0' && char <= '9') || strings.ContainsRune("._-", rune(char))) {
			return "", fmt.Errorf("%s must be ASCII identifier", label)
		}
	}
	return text, nil
}

func virtualInteger(value any, label string) (uint64, error) {
	var number float64
	switch item := value.(type) {
	case float64:
		number = item
	case float32:
		number = float64(item)
	case int:
		number = float64(item)
	case int8:
		number = float64(item)
	case int16:
		number = float64(item)
	case int32:
		number = float64(item)
	case int64:
		number = float64(item)
	case uint:
		number = float64(item)
	case uint8:
		number = float64(item)
	case uint16:
		number = float64(item)
	case uint32:
		number = float64(item)
	case uint64:
		number = float64(item)
	default:
		return 0, fmt.Errorf("%s must be a finite integral JSON number", label)
	}
	if math.IsNaN(number) || math.IsInf(number, 0) || number < 0 ||
		number > float64(virtualSafeInteger) || math.Trunc(number) != number {
		return 0, fmt.Errorf("%s outside safe integer range", label)
	}
	return uint64(number), nil
}

func containsString(values []string, target string) bool {
	for _, value := range values {
		if value == target {
			return true
		}
	}
	return false
}

func virtualEffect(kind string, data map[string]any) Effect {
	return Effect{Kind: kind, Data: data}
}

func virtualReject(operation, reason string) []Effect {
	return []Effect{virtualEffect("io.rejected", map[string]any{
		"operation": operation, "reason": reason,
	})}
}
