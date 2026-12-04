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
