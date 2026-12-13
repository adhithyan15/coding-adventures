package main

import (
	"fmt"
	"path/filepath"
	"sort"
	"strings"
)

// helperOwnerLimits are the five additive limits shared by all checker
// contexts in one production or tests owner. Slots and forwarding hops are
// deliberately absent: they are per-body and per-path maxima respectively.
type helperOwnerLimits struct {
	enteredBodies int
	callerUses    int
	directCalls   int
	objectUses    int
	transferWork  int
}

func defaultHelperOwnerLimits() helperOwnerLimits {
	return helperOwnerLimits{maxHelperSummaryBodies, maxHelperCallerUses, maxHelperDirectCallsites, maxHelperTrackedObjectUses, maxHelperTransferWork}
}

type helperOwnerFailure struct {
	Counter  string
	Owner    string
	File     string
	Offset   int
	Attempt  int
	Limit    int
	EventKey string
}

// helperOwnerLedger is allocated once for each production/tests analysis
// scope. Its bounded key sets prevent checker replay from charging a logical
// source obligation twice; no set grows beyond limit+1.
type helperOwnerLedger struct {
	owner   string
	limits  helperOwnerLimits
	counts  map[string]int
	keys    map[string]map[string]struct{}
	failure map[string]helperOwnerFailure
}

func newHelperOwnerLedger(owner string, limits helperOwnerLimits) *helperOwnerLedger {
	return &helperOwnerLedger{owner: owner, limits: limits, counts: map[string]int{}, keys: map[string]map[string]struct{}{}, failure: map[string]helperOwnerFailure{}}
}

func (ledger *helperOwnerLedger) limit(counter string) int {
	if ledger == nil {
		return 0
	}
	switch counter {
	case "entered reachable bodies":
		return ledger.limits.enteredBodies
	case "inventory references":
		return ledger.limits.callerUses
	case "eligible direct calls":
		return ledger.limits.directCalls
	case "tracked object uses":
		return ledger.limits.objectUses
	case "transfer work":
		return ledger.limits.transferWork
	default:
		return 0
	}
}

func (ledger *helperOwnerLedger) admit(counter, key, file string, offset int) bool {
	if ledger == nil {
		return true
	}
	if _, refused := ledger.failure[counter]; refused {
		return false
	}
	if ledger.keys[counter] == nil {
		ledger.keys[counter] = make(map[string]struct{})
	}
	if _, exists := ledger.keys[counter][key]; exists {
		return true
	}
	limit := ledger.limit(counter)
	if ledger.counts[counter] >= limit {
		attempt := limit
		if attempt < int(^uint(0)>>1) {
			attempt++
		}
		ledger.failure[counter] = helperOwnerFailure{Counter: counter, Owner: ledger.owner, File: cleanOwnerPath(file), Offset: offset, Attempt: attempt, Limit: limit, EventKey: key}
		return false
	}
	ledger.keys[counter][key] = struct{}{}
	ledger.counts[counter]++
	return true
}

func (ledger *helperOwnerLedger) failures() []helperOwnerFailure {
	if ledger == nil {
		return nil
	}
	out := make([]helperOwnerFailure, 0, len(ledger.failure))
	for _, failure := range ledger.failure {
		out = append(out, failure)
	}
	sort.Slice(out, func(i, j int) bool {
		a, b := out[i], out[j]
		if a.Counter != b.Counter {
			return a.Counter < b.Counter
		}
		if a.File != b.File {
			return a.File < b.File
		}
		if a.Offset != b.Offset {
			return a.Offset < b.Offset
		}
		return a.EventKey < b.EventKey
	})
	return out
}

func (failure helperOwnerFailure) Error() string {
	where := failure.File
	if where == "" {
		where = "<source>"
	}
	return fmt.Sprintf("%s:%d: helper summary budget exceeded: %s count %d exceeds %d (owner=%s)", where, failure.Offset, failure.Counter, failure.Attempt, failure.Limit, failure.Owner)
}

func cleanOwnerPath(value string) string {
	if value == "" {
		return ""
	}
	return filepath.ToSlash(filepath.Clean(value))
}

func ownerSourceKey(owner, context, packagePath, file string, offset int, suffix string) string {
	return strings.Join([]string{owner, context, packagePath, cleanOwnerPath(file), fmt.Sprint(offset), suffix}, "\x00")
}
