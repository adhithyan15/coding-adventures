// Package gmnaamonitor models the documented GM-NAA I/O batch phases as a
// portable HOS03 profile. Job outcomes and output records are teaching-model
// markers; this package does not execute an IBM 704 program or perform I/O.
package gmnaamonitor

import (
	"fmt"
	"regexp"
	"unicode/utf8"

	ossimulator "github.com/adhithyan15/coding-adventures/code/packages/go/os-architecture-simulator"
)

const ProfileID = "gm-naa-io-batch-monitor-v1"

const (
	maxJobs      = 16
	maxDeckItems = 64
)

var jobIDPattern = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9._-]*$`)

// Profile is the pure GM-NAA I/O teaching profile.
type Profile struct{}

func (Profile) ID() string { return ProfileID }

func (Profile) InitialState() any {
	return map[string]any{
		"phase":          "idle",
		"batchId":        nil,
		"jobs":           []any{},
		"nextJobIndex":   0,
		"binaryRecords":  []any{},
		"decimalRecords": []any{},
	}
}

func (Profile) Transition(value any, _ uint64, stimulus ossimulator.Stimulus) (any, []ossimulator.Effect, error) {
	state, ok := value.(map[string]any)
	if !ok {
		return nil, nil, fmt.Errorf("GM-NAA state must be an object")
	}
	phase, ok := state["phase"].(string)
	if !ok || !oneOf(phase, "idle", "input-translation", "compute", "output-translation", "complete") {
		return nil, nil, fmt.Errorf("GM-NAA state has an invalid phase")
	}
	batchID, batchIDOK := state["batchId"].(string)
	jobs, jobsOK := state["jobs"].([]any)
	nextJobIndex, nextIndexOK := integerValue(state["nextJobIndex"])
	binaryRecords, binaryOK := state["binaryRecords"].([]any)
	decimalRecords, decimalOK := state["decimalRecords"].([]any)
	if (!batchIDOK && state["batchId"] != nil) || !jobsOK || !nextIndexOK || !binaryOK || !decimalOK {
		return nil, nil, fmt.Errorf("GM-NAA state has invalid fields")
	}
	if nextJobIndex < 0 || nextJobIndex > len(jobs) || len(jobs) > maxJobs || len(binaryRecords) > maxJobs || len(decimalRecords) > maxJobs {
		return nil, nil, fmt.Errorf("GM-NAA state exceeds invariant bounds")
	}

	switch stimulus.Kind {
	case "batch.submit":
		if phase != "idle" {
			return state, []ossimulator.Effect{effect("batch.rejected", map[string]any{"reason": "batch-already-started"})}, nil
		}
		parsed, reason := parseBatch(stimulus.Data)
		if reason != "" {
			return state, []ossimulator.Effect{effect("batch.rejected", map[string]any{"reason": reason})}, nil
		}
		state["phase"] = "input-translation"
		state["batchId"] = parsed.batchID
		state["jobs"] = parsed.jobs
		state["nextJobIndex"] = float64(0)
		state["binaryRecords"] = []any{}
		state["decimalRecords"] = []any{}
		return state, []ossimulator.Effect{effect("batch.accepted", map[string]any{
			"batchId":  parsed.batchID,
			"jobCount": float64(len(parsed.jobs)),
		})}, nil

	case "job.result":
		jobID, _ := stimulus.Data["jobId"].(string)
		if phase != "compute" {
			return state, []ossimulator.Effect{effect("job.result.rejected", map[string]any{
				"jobId": jobID, "reason": "phase-not-compute",
			})}, nil
		}
		if !hasExactKeys(stimulus.Data, "jobId", "outcome") || !validResultJobID(jobID) {
			return state, []ossimulator.Effect{effect("job.result.rejected", map[string]any{
				"jobId": jobID, "reason": "malformed-result",
			})}, nil
		}
		outcome, outcomeIsString := stimulus.Data["outcome"].(string)
		if !outcomeIsString {
			return state, []ossimulator.Effect{effect("job.result.rejected", map[string]any{
				"jobId": jobID, "reason": "malformed-result",
			})}, nil
		}
		if nextJobIndex >= len(jobs) {
			return nil, nil, fmt.Errorf("GM-NAA state has no next job")
		}
		job, ok := jobs[nextJobIndex].(map[string]any)
		if !ok {
			return nil, nil, fmt.Errorf("GM-NAA state contains an invalid job")
		}
		if jobID != job["jobId"] {
			return state, []ossimulator.Effect{effect("job.result.rejected", map[string]any{
				"jobId": jobID, "reason": "job-id-not-next",
			})}, nil
		}
		if !oneOf(outcome, "success", "failure") {
			return state, []ossimulator.Effect{effect("job.result.rejected", map[string]any{
				"jobId": jobID, "reason": "invalid-outcome",
			})}, nil
		}

		job["result"] = outcome
		marker := "program-output-marker"
		effects := make([]ossimulator.Effect, 0, 5)
		if outcome == "failure" {
			marker = "selective-core-map-dump-marker"
			effects = append(effects,
				effect("job.failed", map[string]any{"jobId": jobID}),
				effect("memory.dump-marked", map[string]any{"jobId": jobID, "kind": "selective-core-map"}),
			)
		} else {
			effects = append(effects, effect("job.completed", map[string]any{"jobId": jobID}))
		}
		binaryRecords = append(binaryRecords, map[string]any{"jobId": jobID, "kind": marker})
		effects = append(effects, effect("job.accounted", map[string]any{
			"jobId": jobID, "accountingTag": job["accountingTag"],
		}))
		nextJobIndex++
		state["nextJobIndex"] = float64(nextJobIndex)
		state["binaryRecords"] = binaryRecords
		if nextJobIndex < len(jobs) {
			nextJob, ok := jobs[nextJobIndex].(map[string]any)
			if !ok {
				return nil, nil, fmt.Errorf("GM-NAA state contains an invalid next job")
			}
			effects = append(effects, effect("monitor.continued", map[string]any{
				"batchId": batchID, "nextJobId": nextJob["jobId"],
			}))
		} else {
			state["phase"] = "output-translation"
			effects = append(effects, effect("batch.output-phase-ready", map[string]any{
				"batchId": batchID, "recordCount": float64(len(binaryRecords)),
			}))
		}
		return state, effects, nil

	case "clock.tick":
		switch phase {
		case "input-translation":
			state["phase"] = "compute"
			return state, []ossimulator.Effect{effect("batch.input-translated", map[string]any{
				"batchId": batchID, "jobCount": float64(len(jobs)),
			})}, nil
		case "output-translation":
			records := make([]any, len(binaryRecords))
			for i, raw := range binaryRecords {
				record, ok := raw.(map[string]any)
				if !ok {
					return nil, nil, fmt.Errorf("GM-NAA state contains an invalid binary record")
				}
				records[i] = map[string]any{
					"jobId": record["jobId"], "kind": record["kind"], "format": "decimal",
				}
			}
			state["phase"] = "complete"
			state["decimalRecords"] = records
			return state, []ossimulator.Effect{effect("batch.output-translated", map[string]any{
				"batchId": batchID, "records": cloneRecords(records),
			})}, nil
		default:
			return ignored(state, "clock.tick", "phase-does-not-advance")
		}

	default:
		return state, []ossimulator.Effect{effect("stimulus.ignored", map[string]any{
			"kind": stimulus.Kind, "reason": "unsupported-by-profile",
		})}, nil
	}
}

type parsedBatch struct {
	batchID string
	jobs    []any
}

func parseBatch(data map[string]any) (parsedBatch, string) {
	batchID, batchOK := data["batchId"].(string)
	jobs, jobsOK := data["jobs"].([]any)
	if !hasExactKeys(data, "batchId", "jobs") || !batchOK || utf8.RuneCountInString(batchID) == 0 || utf8.RuneCountInString(batchID) > 64 || !jobsOK {
		return parsedBatch{}, "malformed-batch"
	}
	if len(jobs) == 0 || len(jobs) > maxJobs {
		return parsedBatch{}, "invalid-job-count"
	}
	parsed := make([]any, len(jobs))
	jobIDs := make(map[string]struct{}, len(jobs))
	inputs := make([]map[string]any, len(jobs))
	for i, raw := range jobs {
		job, ok := raw.(map[string]any)
		jobID, idOK := job["jobId"].(string)
		accountingTag, tagOK := job["accountingTag"].(string)
		if !ok || len(job) > 4 || !idOK || !validJobID(jobID) || !tagOK || utf8.RuneCountInString(accountingTag) == 0 || utf8.RuneCountInString(accountingTag) > 64 {
			return parsedBatch{}, "malformed-batch"
		}
		for key := range job {
			if !oneOf(key, "jobId", "accountingTag", "coreMapDeclared", "deckItems") {
				return parsedBatch{}, "malformed-batch"
			}
		}
		if _, exists := jobIDs[jobID]; exists {
			return parsedBatch{}, "duplicate-job-id"
		}
		jobIDs[jobID] = struct{}{}
		inputs[i] = job
	}
	for _, job := range inputs {
		declared, ok := job["coreMapDeclared"].(bool)
		if !ok || !declared {
			return parsedBatch{}, "core-map-required"
		}
	}
	for i, job := range inputs {
		items, ok := job["deckItems"].([]any)
		if !ok || len(items) == 0 || len(items) > maxDeckItems {
			return parsedBatch{}, "invalid-deck-items"
		}
		copiedItems := make([]any, len(items))
		for itemIndex, rawItem := range items {
			item, ok := rawItem.(map[string]any)
			kind, kindOK := item["kind"].(string)
			if !ok || !hasExactKeys(item, "kind") || !kindOK || !oneOf(kind, "accounting", "control", "program", "data") {
				return parsedBatch{}, "invalid-deck-items"
			}
			copiedItems[itemIndex] = map[string]any{"kind": kind}
		}
		parsed[i] = map[string]any{
			"jobId": job["jobId"], "accountingTag": job["accountingTag"],
			"coreMapDeclared": true, "deckItems": copiedItems, "result": nil,
		}
	}
	return parsedBatch{batchID: batchID, jobs: parsed}, ""
}

func validJobID(value string) bool {
	return len(value) > 0 && len(value) <= 64 && jobIDPattern.MatchString(value)
}

func validResultJobID(value string) bool {
	return utf8.RuneCountInString(value) > 0 && utf8.RuneCountInString(value) <= 64
}

func integerValue(value any) (int, bool) {
	if number, ok := value.(int); ok {
		return number, number >= 0 && number <= maxJobs
	}
	number, ok := value.(float64)
	if !ok || number < 0 || number > maxJobs || number != float64(int(number)) {
		return 0, false
	}
	return int(number), true
}

func hasExactKeys(value map[string]any, keys ...string) bool {
	if len(value) != len(keys) {
		return false
	}
	for _, key := range keys {
		if _, exists := value[key]; !exists {
			return false
		}
	}
	return true
}

func oneOf(value string, choices ...string) bool {
	for _, choice := range choices {
		if value == choice {
			return true
		}
	}
	return false
}

func effect(kind string, data map[string]any) ossimulator.Effect {
	return ossimulator.Effect{Kind: kind, Data: data}
}

func ignored(state map[string]any, stimulusKind, reason string) (map[string]any, []ossimulator.Effect, error) {
	return state, []ossimulator.Effect{effect("stimulus.ignored", map[string]any{
		"kind": stimulusKind, "reason": reason,
	})}, nil
}

func cloneRecords(records []any) []any {
	cloned := make([]any, len(records))
	for i, raw := range records {
		record, _ := raw.(map[string]any)
		cloned[i] = map[string]any{
			"jobId": record["jobId"], "kind": record["kind"], "format": record["format"],
		}
	}
	return cloned
}
