package main

import (
	"fmt"
	"go/ast"
	"go/types"
	"strings"
	"testing"
)

func helperBudgetInputs(t *testing.T, source string) (*directHelperAnalysis, *helperOriginFlow) {
	t.Helper()
	fset, file, info := typecheckHelperSource(t, source)
	analysis := analyzeDirectHelperSummaries("production", map[string]*ast.File{"budget.go": file}, map[string]*types.Info{"budget.go": info}, fset)
	flow := &helperOriginFlow{
		analysis:          analysis,
		objects:           make(map[types.Object]helperTokenSet),
		unknownObjects:    make(map[types.Object]bool),
		unknownParameters: make(map[*directHelperParameter]bool),
		depths:            make(map[types.Object]map[acquisitionToken]int),
	}
	return analysis, flow
}

func seedHelperBudgetReachability(analysis *directHelperAnalysis, flow *helperOriginFlow) {
	for _, function := range analysis.functions {
		for _, parameter := range function.params {
			if parameter == nil {
				continue
			}
			flow.objects[parameter.object] = helperTokenSet{{scope: "production", file: "budget.go", offset: 1, kind: "connection", action: "connect", target: "192.0.2.1:80", resultOrdinal: 0}: {}}
		}
	}
}

func budgetCounters(t *testing.T, source string, reachable bool) (*directHelperAnalysis, *helperOriginFlow) {
	t.Helper()
	analysis, flow := helperBudgetInputs(t, source)
	if reachable {
		seedHelperBudgetReachability(analysis, flow)
	}
	return analysis, flow
}

func requireBudgetOutcome(t *testing.T, analysis *directHelperAnalysis, flow *helperOriginFlow, wantCounter string, wantValue int) {
	t.Helper()
	analysis.computeBudgets(flow)
	if wantCounter == "" {
		if len(analysis.budgetError) != 0 {
			t.Fatalf("unexpected budget failures: %+v", analysis.budgetError)
		}
		return
	}
	if len(analysis.budgetError) != 1 || analysis.budgetError[0].Counter != wantCounter || analysis.budgetError[0].Count != wantValue {
		t.Fatalf("budget failures = %+v, want only %q at count %d", analysis.budgetError, wantCounter, wantValue)
	}
}

func helperFunctionSource(count int) string {
	var source strings.Builder
	source.WriteString("package fixture\nimport \"net\"\n")
	for index := 0; index < count; index++ {
		source.WriteString(fmt.Sprintf("func helper%04d(conn net.Conn) {}\n", index))
	}
	return source.String()
}

func TestHelperSummaryBodyBudgetBoundary(t *testing.T) {
	for _, count := range []int{maxHelperSummaryBodies, maxHelperSummaryBodies + 1} {
		t.Run(fmt.Sprint(count), func(t *testing.T) {
			analysis, flow := budgetCounters(t, helperFunctionSource(count), true)
			if count == maxHelperSummaryBodies {
				requireBudgetOutcome(t, analysis, flow, "", 0)
			} else {
				requireBudgetOutcome(t, analysis, flow, "summary bodies", count)
			}
		})
	}
}

func helperValueUseSource(count int) string {
	var source strings.Builder
	source.WriteString("package fixture\nimport \"net\"\nfunc helper(conn net.Conn) {}\n")
	for index := 0; index < count; index++ {
		source.WriteString(fmt.Sprintf("var value%04d = helper\n", index))
	}
	return source.String()
}

func TestHelperCallerInventoryBudgetBoundary(t *testing.T) {
	for _, count := range []int{maxHelperCallerUses, maxHelperCallerUses + 1} {
		t.Run(fmt.Sprint(count), func(t *testing.T) {
			analysis, flow := budgetCounters(t, helperValueUseSource(count), false)
			if count == maxHelperCallerUses {
				requireBudgetOutcome(t, analysis, flow, "", 0)
			} else {
				requireBudgetOutcome(t, analysis, flow, "caller inventory", count)
			}
		})
	}
}

func helperCallsiteSource(count int) string {
	var source strings.Builder
	source.WriteString("package fixture\nimport \"net\"\nfunc helper(conn net.Conn) {}\nfunc caller() {\n")
	for index := 0; index < count; index++ {
		source.WriteString("helper(nil)\n")
	}
	source.WriteString("}\n")
	return source.String()
}

func TestHelperCallsiteBudgetBoundary(t *testing.T) {
	for _, count := range []int{maxHelperDirectCallsites, maxHelperDirectCallsites + 1} {
		t.Run(fmt.Sprint(count), func(t *testing.T) {
			analysis, flow := budgetCounters(t, helperCallsiteSource(count), false)
			if count == maxHelperDirectCallsites {
				requireBudgetOutcome(t, analysis, flow, "", 0)
			} else {
				requireBudgetOutcome(t, analysis, flow, "direct helper callsites", count)
			}
		})
	}
}

func helperObjectUseSource(count int) string {
	var source strings.Builder
	source.WriteString("package fixture\nimport \"net\"\nfunc helper(conn net.Conn) {\n")
	for index := 0; index < count; index++ {
		source.WriteString("_ = conn.Close()\n")
	}
	source.WriteString("}\n")
	return source.String()
}

func TestHelperObjectUseBudgetBoundary(t *testing.T) {
	for _, count := range []int{maxHelperTrackedObjectUses, maxHelperTrackedObjectUses + 1} {
		t.Run(fmt.Sprint(count), func(t *testing.T) {
			analysis, flow := budgetCounters(t, helperObjectUseSource(count), true)
			if count == maxHelperTrackedObjectUses {
				requireBudgetOutcome(t, analysis, flow, "", 0)
			} else {
				requireBudgetOutcome(t, analysis, flow, "tracked object uses", count)
			}
		})
	}
}

func helperSlotSource(localCount int) string {
	var source strings.Builder
	source.WriteString("package fixture\nimport \"net\"\nfunc helper(conn net.Conn) {\n")
	for index := 0; index < localCount; index++ {
		source.WriteString(fmt.Sprintf("var local%02d net.Conn\n_ = local%02d\n", index, index))
	}
	source.WriteString("}\n")
	return source.String()
}

func TestHelperTrackedSlotBudgetBoundary(t *testing.T) {
	for _, locals := range []int{maxHelperTrackedSlotsPerBody - 1, maxHelperTrackedSlotsPerBody} {
		t.Run(fmt.Sprint(locals+1), func(t *testing.T) {
			analysis, flow := budgetCounters(t, helperSlotSource(locals), true)
			if locals+1 == maxHelperTrackedSlotsPerBody {
				requireBudgetOutcome(t, analysis, flow, "", 0)
			} else {
				requireBudgetOutcome(t, analysis, flow, "tracked slots per body", locals+1)
			}
		})
	}
}

func helperHopSource(hops int) string {
	var source strings.Builder
	source.WriteString("package fixture\nimport \"net\"\n")
	edges := hops - 1
	for index := 0; index <= edges; index++ {
		if index == edges {
			source.WriteString(fmt.Sprintf("func hop%02d(conn net.Conn) { _ = conn.Close() }\n", index))
		} else {
			source.WriteString(fmt.Sprintf("func hop%02d(conn net.Conn) { hop%02d(conn) }\n", index, index+1))
		}
	}
	source.WriteString(fmt.Sprintf("func caller() { conn, _ := net.Dial(\"tcp\", \"192.0.2.9:4009\"); hop00(conn) }\n"))
	return source.String()
}

func TestHelperForwardingHopBudgetBoundary(t *testing.T) {
	for _, hops := range []int{maxHelperForwardingHops, maxHelperForwardingHops + 1} {
		t.Run(fmt.Sprint(hops), func(t *testing.T) {
			fset, file, info := typecheckHelperSource(t, helperHopSource(hops))
			scope := &sourceScope{name: "production", files: map[string]*ast.File{"budget.go": file}, fset: fset}
			flow := buildHelperOriginFlow(scope, map[string]*types.Info{"budget.go": info})
			if flow.analysis.counts.MaxHops != hops {
				t.Fatalf("forwarding depth = %d, want %d", flow.analysis.counts.MaxHops, hops)
			}
			if hops == maxHelperForwardingHops {
				if len(flow.analysis.budgetError) != 0 {
					t.Fatalf("boundary helper chain unexpectedly failed: %+v", flow.analysis.budgetError)
				}
			} else {
				if len(flow.analysis.budgetError) != 1 || flow.analysis.budgetError[0].Counter != "forwarding hops" || flow.analysis.budgetError[0].Count != hops {
					t.Fatalf("+1 helper chain budget failures = %+v", flow.analysis.budgetError)
				}
			}
		})
	}
}

func TestHelperTransferWorkBudgetBoundary(t *testing.T) {
	// One assignment contributes exactly three body AST nodes. The block adds
	// one, so this source reaches the 65,536-unit boundary exactly.
	for _, extraEmpty := range []bool{false, true} {
		count := maxHelperTransferWork / 3
		source := "package fixture\nimport \"net\"\nfunc helper(conn net.Conn) {" + strings.Repeat("_ = 1;", count) + "}"
		if extraEmpty {
			source = "package fixture\nimport \"net\"\nfunc helper(conn net.Conn) {" + strings.Repeat("_ = 1;", count) + ";}"
		}
		analysis, flow := budgetCounters(t, source, true)
		if extraEmpty {
			requireBudgetOutcome(t, analysis, flow, "transfer work", maxHelperTransferWork+1)
		} else {
			requireBudgetOutcome(t, analysis, flow, "", 0)
			if analysis.counts.Work != maxHelperTransferWork {
				t.Fatalf("transfer work = %d, want exact boundary %d", analysis.counts.Work, maxHelperTransferWork)
			}
		}
	}
}

func helperResultOccurrenceSource(reads int) string {
	var source strings.Builder
	source.Grow(160 + reads*18)
	source.WriteString("//line logical-only.go:900\npackage fixture\nimport \"net\"\nfunc identity(conn net.Conn) net.Conn { return conn }\nfunc caller() { conn, _ := net.Dial(\"tcp\", \"192.0.2.77:4077\"); out := identity(conn); ")
	for index := 0; index < reads; index++ {
		source.WriteString("_ = out.Close();")
	}
	source.WriteString("}\n")
	return source.String()
}

func TestHelperResultOccurrenceStorageBoundaryAndPlusOne(t *testing.T) {
	for _, reads := range []int{maxHelperResultOccurrences - 1, maxHelperResultOccurrences} {
		name := "boundary"
		if reads == maxHelperResultOccurrences {
			name = "plus-one"
		}
		t.Run(name, func(t *testing.T) {
			source := helperResultOccurrenceSource(reads)
			fset, file, info := typecheckHelperSource(t, source)
			files := map[string]*ast.File{"fixture.go": file}
			infos := map[string]*types.Info{"fixture.go": info}
			scopeName := "production"
			contextName := "single-context"
			if name == "plus-one" {
				scopeName = "tests"
				contextName = "internal-tests"
			}
			scope := &sourceScope{name: scopeName, files: files, fset: fset}
			if contextName != "single-context" {
				scope.typedContexts = []netTypedContext{{name: contextName, files: files, infos: infos, complete: true}}
			}
			analysis := analyzeDirectHelperSummaries(scopeName, files, infos, fset)
			index := buildHelperObjectOccurrences(scope, infos, analysis)
			wantEntries := 1 + reads // one result-local write plus one exact Uses identifier per Close receiver
			if name == "boundary" {
				if index.count != wantEntries || index.resultOccurrenceError != nil {
					t.Fatalf("result occurrence index count=%d refusal=%+v, want exactly %d admitted entries", index.count, index.resultOccurrenceError, wantEntries)
				}
			} else if index.count != maxHelperResultOccurrences || index.resultOccurrenceError == nil || index.tokenCreationsExceeded {
				t.Fatalf("+1 result occurrence index count=%d refusal=%+v token-overflow=%v; want separate scratch refusal at attempted %d", index.count, index.resultOccurrenceError, index.tokenCreationsExceeded, maxHelperResultOccurrences+1)
			}

			flow := buildHelperOriginFlow(scope, infos)
			if len(flow.analysis.preflightFailures) != 0 {
				t.Fatalf("fixture unexpectedly crossed a normative helper counter: %+v", flow.analysis.preflightFailures)
			}
			counts := flow.analysis.counts
			if flow.tokenCreations != 1 {
				t.Fatalf("scratch fixture token creations=%d, want one recognized Dial result", flow.tokenCreations)
			}
			if counts.Bodies > maxHelperSummaryBodies || counts.CallerUses > maxHelperCallerUses || counts.Callsites > maxHelperDirectCallsites || counts.ObjectUses > maxHelperTrackedObjectUses || counts.MaxHops > maxHelperForwardingHops {
				t.Fatalf("scratch fixture crossed a normative cardinality counter: %+v", counts)
			}
			for key, slots := range counts.SlotsPerBody {
				if slots > maxHelperTrackedSlotsPerBody {
					t.Fatalf("scratch fixture crossed tracked slots for %+v: %d", key, slots)
				}
			}
			if flow.analysis.counts.Work >= maxHelperTransferWork {
				t.Fatalf("fixture's normative transfer work=%d must remain below %d", flow.analysis.counts.Work, maxHelperTransferWork)
			}
			totalSlots := 0
			for _, slots := range counts.SlotsPerBody {
				totalSlots += slots
			}
			attemptedOccurrences := index.count
			if index.resultOccurrenceError != nil {
				attemptedOccurrences++
			}
			t.Logf("sourceBytes=%d resultOccurrencesRetained=%d resultOccurrencesAttempted=%d processedPrefixTokenCreations=%d normative={bodies:%d callerUses:%d callsites:%d objectUses:%d slots:%d maxHops:%d work:%d}", len(source), index.count, attemptedOccurrences, flow.tokenCreations, counts.Bodies, counts.CallerUses, counts.Callsites, counts.ObjectUses, totalSlots, counts.MaxHops, counts.Work)
			if name == "boundary" {
				if !flow.precisionAllowed || !flow.resultSafe[analysis.callSites[0].call] || len(flow.errors) != 0 {
					t.Fatalf("boundary helper result did not remain precise: allowed=%v resultSafe=%v errors=%v", flow.precisionAllowed, flow.resultSafe, flow.errors)
				}
			} else {
				if flow.precisionAllowed || len(flow.errors) != 1 || !strings.Contains(flow.errors[0], "result-occurrence index storage count 65537 exceeds 65536") || !strings.Contains(flow.errors[0], "scope=tests context=internal-tests") || !strings.Contains(flow.errors[0], "fixture.go:") || strings.Contains(flow.errors[0], "logical-only.go") {
					t.Fatalf("+1 scratch refusal must be distinct and deterministic: allowed=%v errors=%v", flow.precisionAllowed, flow.errors)
				}
				if flow.budgetExceeded || flow.transferWork >= maxHelperTransferWork {
					t.Fatalf("scratch refusal must not masquerade as normative work exhaustion: exceeded=%v work=%d", flow.budgetExceeded, flow.transferWork)
				}
				if len(flow.supportedArgs) != 0 || len(flow.resultSafe) != 0 || len(flow.originsByUse) != 0 || len(flow.facts) != 0 {
					t.Fatalf("scratch refusal must publish no partial A1 proofs: args=%v results=%v uses=%v facts=%v", flow.supportedArgs, flow.resultSafe, flow.originsByUse, flow.facts)
				}
			}

			detected := classifyNetOperations(scope, infos)
			if !hasDetection(detected, "net:connect:192.0.2.77:4077") {
				t.Fatalf("recognized acquisition must remain visible: %+v", detected)
			}
			if name == "boundary" {
				if hasCoarseNetFinding(detected) || len(scope.analysisErrors) != 0 {
					t.Fatalf("exact boundary should discharge the result use: detections=%+v errors=%v", detected, scope.analysisErrors)
				}
			} else if !hasCoarseNetFinding(detected) || !containsSubstring(scope.analysisErrors, "result-occurrence index storage count 65537 exceeds 65536") {
				t.Fatalf("+1 must retain coarse use and named scratch refusal: detections=%+v errors=%v", detected, scope.analysisErrors)
			}
		})
	}
}

func helperResultOccurrenceAndHopOverflowSource(reads int) string {
	var source strings.Builder
	source.Grow(512 + reads*18)
	source.WriteString("//line logical-only.go:900\npackage fixture\nimport \"net\"\n")
	for index := 0; index <= maxHelperForwardingHops; index++ {
		if index == maxHelperForwardingHops {
			source.WriteString(fmt.Sprintf("func hop%02d(conn net.Conn) { _ = conn.Close() }\n", index))
		} else {
			source.WriteString(fmt.Sprintf("func hop%02d(conn net.Conn) { hop%02d(conn) }\n", index, index+1))
		}
	}
	source.WriteString("func identity(conn net.Conn) net.Conn { return conn }\nfunc caller() { conn, _ := net.Dial(\"tcp\", \"192.0.2.78:4078\"); hop00(conn); out := identity(conn); ")
	for index := 0; index < reads; index++ {
		source.WriteString("_ = out.Close();")
	}
	source.WriteString("}\n")
	return source.String()
}

func TestResultOccurrenceRefusalCleanupSurvivesLaterHopBudgetReturn(t *testing.T) {
	source := helperResultOccurrenceAndHopOverflowSource(maxHelperResultOccurrences)
	fset, file, info := typecheckHelperSource(t, source)
	files := map[string]*ast.File{"fixture.go": file}
	infos := map[string]*types.Info{"fixture.go": info}
	scope := &sourceScope{name: "production", files: files, fset: fset}
	flow := buildHelperOriginFlow(scope, infos)
	if !flow.budgetExceeded || flow.precisionAllowed || len(flow.errors) != 2 {
		t.Fatalf("simultaneous scratch/hop refusal = exceeded %v precision %v errors %v", flow.budgetExceeded, flow.precisionAllowed, flow.errors)
	}
	if !containsSubstring(flow.errors, "result-occurrence index storage count 65537 exceeds 65536") || !containsSubstring(flow.errors, "forwarding hops count 9 exceeds 8") {
		t.Fatalf("both distinct refusal diagnostics must survive the later budget return: %v", flow.errors)
	}
	if len(flow.supportedArgs) != 0 || len(flow.resultSafe) != 0 || len(flow.originsByUse) != 0 || len(flow.facts) != 0 || len(flow.objects) != 0 || len(flow.depths) != 0 || len(flow.certifiedObjects) != 0 {
		t.Fatalf("deferred scratch refusal cleanup leaked proof state: args=%v results=%v uses=%v facts=%v origins=%v depths=%v certified=%v", flow.supportedArgs, flow.resultSafe, flow.originsByUse, flow.facts, flow.objects, flow.depths, flow.certifiedObjects)
	}
}
