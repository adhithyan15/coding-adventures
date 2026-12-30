package neuralforwardsat

import (
	"errors"
	"strings"
	"testing"

	sat "github.com/adhithyan15/coding-adventures/code/packages/go/sat-solver"
)

func TestAllThreeNodeTopologies(t *testing.T) {
	accepted := 0
	for mask := uint8(0); mask < 64; mask++ {
		acyclic, err := verify(example(mask), solveWithSAT)
		if err != nil {
			t.Fatalf("edge mask %06b: %v", mask, err)
		}
		if acyclic {
			accepted++
		}
	}
	if accepted != 25 {
		t.Fatalf("accepted %d of 64 topologies, want 25", accepted)
	}
}

func TestSolverFaultsFailClosed(t *testing.T) {
	offline := errors.New("solver unavailable")
	for _, tc := range []struct {
		name   string
		mask   uint8
		status sat.SolveResult
		model  []bool
		fault  error
		want   string
	}{
		{name: "dependency error", fault: offline, want: offline.Error()},
		{name: "budget exhausted", status: sat.SolveUnknown, want: "unknown"},
		{name: "missing model", status: sat.SolveSat, want: "invalid SAT witness"},
		{name: "duplicate position", status: sat.SolveSat, model: []bool{true, false, false, true, false, false, false, false, true}, want: "invalid SAT witness"},
		{name: "backwards edge", mask: 1, status: sat.SolveSat, model: []bool{false, true, false, true, false, false, false, false, true}, want: "invalid SAT witness"},
		{name: "false UNSAT on DAG", status: sat.SolveUnsat, want: "solver and permutation oracle disagree"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			calls := 0
			solve := func([][]sat.Lit) (sat.SolveResult, []bool, error) {
				calls++
				return tc.status, tc.model, tc.fault
			}
			if _, err := verify(example(tc.mask), solve); err == nil || !strings.Contains(err.Error(), tc.want) {
				t.Fatalf("got %v, want %q", err, tc.want)
			}
			if calls != 1 {
				t.Fatalf("solver called %d times, want one", calls)
			}
		})
	}
}

func TestRetryAfterSolverFaults(t *testing.T) {
	network := example(1 | 2 | 8)
	failures := 2
	solve := func(clauses [][]sat.Lit) (sat.SolveResult, []bool, error) {
		if failures > 0 {
			failures--
			// This input belongs to the call. A broken provider can mutate
			// it, but the next verification must get fresh constraints.
			clauses[0][0] ^= 1
			return sat.SolveUnknown, nil, errors.New("transient solver failure")
		}
		return solveWithSAT(clauses)
	}
	for range 2 {
		if _, err := verify(network, solve); err == nil {
			t.Fatal("a fault counted as solver evidence")
		}
	}
	if acyclic, err := verify(network, solve); err != nil || !acyclic {
		t.Fatalf("fresh verification after two faults: acyclic=%t, err=%v", acyclic, err)
	}
}

func FuzzCompilerAgainstSAT(f *testing.F) {
	f.Add(uint8(0), []byte{}, int8(-2))
	f.Add(uint8(1|4), []byte{2, 3, 5}, int8(1))
	f.Add(uint8(1|2|8), []byte{0, 255, 21, 64, 7, 4, 3, 2, 1}, int8(127))
	f.Fuzz(func(t *testing.T, mask uint8, data []byte, x int8) {
		network := example(mask & 63)
		network.input = int(x % 9)
		for i := range network.weights {
			if i < len(data) {
				network.weights[i] = int(data[i]%7) - 3
			}
		}
		if _, err := verify(network, solveWithSAT); err != nil {
			t.Fatal(err)
		}
	})
}
