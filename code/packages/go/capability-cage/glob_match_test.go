package capabilitycage

import (
	"strings"
	"testing"
)

// recursiveGlob is the matcher matchGlob replaced, kept as the reference for
// its semantics. It is exponential in the number of stars, so it only ever
// sees small inputs.
func recursiveGlob(pattern, target string) bool {
	if pattern == "" {
		return target == ""
	}
	if pattern == "*" {
		return !strings.Contains(target, "/")
	}
	if pattern[0] != '*' {
		return target != "" && pattern[0] == target[0] &&
			recursiveGlob(pattern[1:], target[1:])
	}
	if recursiveGlob(pattern[1:], target) {
		return true
	}
	return target != "" && target[0] != '/' && recursiveGlob(pattern, target[1:])
}

// words returns every string over alphabet of at most length bytes.
func words(alphabet string, length int) []string {
	all := []string{""}
	last := all
	for i := 0; i < length; i++ {
		var next []string
		for _, word := range last {
			for _, c := range alphabet {
				next = append(next, word+string(c))
			}
		}
		all = append(all, next...)
		last = next
	}
	return all
}

func TestMatchGlobAgreesWithTheRecursiveReference(t *testing.T) {
	targets := words("ab/*", 5)
	for _, pattern := range words("ab/*", 6) {
		for _, target := range targets {
			if got, want := matchGlob(pattern, target), recursiveGlob(pattern, target); got != want {
				t.Fatalf("matchGlob(%q, %q) = %v, want %v", pattern, target, got, want)
			}
		}
	}
}

// The recursive matcher does not finish on these inputs; the test timeout is
// the guard, so no clock is read.
func TestMatchGlobIsNotExponential(t *testing.T) {
	held := "/dev/ttyU" + strings.Repeat("*a", 200) + "*b"
	requested := "/dev/ttyU" + strings.Repeat("a", 20000)
	if matchCapabilityTarget("serial", "read", held, requested) {
		t.Fatal("a request without the final b must not be covered")
	}
	if !matchCapabilityTarget("serial", "read", held, requested+"b") {
		t.Fatal("a request with the final b must be covered")
	}
}
