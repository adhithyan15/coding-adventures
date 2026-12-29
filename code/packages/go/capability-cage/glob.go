// Glob matching for capability target patterns.
//
// Capability targets use a restricted glob syntax designed for security:
//
//  1. Bare "*" — matches any target string. Used for broad access declarations
//     like "read any file" (use sparingly; prefer specific paths).
//  2. Pattern with "*" — the star matches any sequence of characters within
//     a single path segment (does not cross "/" boundaries). This prevents
//     a pattern like "grammars/*.tokens" from accidentally matching
//     "grammars/evil/../../etc/passwd".
//  3. Literal — an exact string match with no wildcards.
//
// Path normalization is applied before matching to prevent traversal attacks:
// both the declared target and the actual path are cleaned via path.Clean
// (slash-based, not OS-specific) before comparison. This means a caller
// cannot bypass a restriction by passing "../../../grammars/verilog.tokens"
// when the manifest declares "grammars/verilog.tokens".
package capabilitycage

import (
	"path"
	"strings"
)

// matchTarget reports whether the declared target pattern covers the
// requested access target.
//
// Rules (applied in order):
//  0. "web-storage:" strings match only by exact string.
//  1. Bare "*" matches everything.
//  2. Both strings are path-normalized (path.Clean) before further checks.
//  3. If the pattern contains no "*", require exact equality.
//  4. If the pattern contains "*", use glob matching where "*" matches any
//     sequence of non-"/" characters.
func matchTarget(pattern, target string) bool {
	// Rule 0: browser storage is not a path. A "web-storage:" string on either
	// side matches only itself, so no path pattern, "*" included, covers it.
	if strings.HasPrefix(pattern, webStoragePrefix) || strings.HasPrefix(target, webStoragePrefix) {
		return pattern == target && webStorageTarget.MatchString(pattern)
	}

	// Rule 1: bare wildcard matches anything.
	if pattern == "*" {
		return true
	}

	// Rule 2: normalize paths to prevent traversal tricks.
	// path.Clean handles "//", ".", "..", etc. in a platform-neutral way.
	normalizedPattern := path.Clean(pattern)
	normalizedTarget := path.Clean(target)

	// Rule 3: no wildcards — require exact equality.
	if !strings.Contains(normalizedPattern, "*") {
		return normalizedPattern == normalizedTarget
	}

	// Rule 4: glob matching.
	return matchGlob(normalizedPattern, normalizedTarget)
}

// matchCapabilityTarget routes a check to the matcher its category calls for.
//
// Device targets are compared as whole strings and never reach the path
// matcher: path.Clean and "*" mean nothing to a device name. The only patterns
// are a lone "*" and the restricted serial glob.
//
//	held               requested          covered?
//	audio "default"    "studio-monitors"  no
//	audio "*"          "default"          yes
//	serial ttyUSB*     /dev/ttyUSB1       yes
//	serial ttyUSB*     gps-receiver       no
func matchCapabilityTarget(category, action, held, requested string) bool {
	if !isDeviceCategory(category) {
		return matchTarget(held, requested)
	}
	// Both sides must be well-formed; a malformed request is never a subset.
	if !validTarget(category, action, held) || !validTarget(category, action, requested) {
		return false
	}
	// "*" is valid only for audio, gpu, bluetooth and hid, so validTarget
	// above already rejects a held "*" anywhere else.
	if held == requested || held == "*" {
		return true
	}
	// A serial glob covers a literal path only: a requested pattern cannot be
	// shown to be a subset, so it is refused.
	return category == "serial" && strings.HasPrefix(held, "/dev/") &&
		!strings.Contains(requested, "*") && strings.HasPrefix(requested, "/dev/") &&
		matchGlob(held, requested)
}

// matchGlob performs glob matching where "*" matches any sequence of
// characters that does not include "/".
//
// It is greedy and iterative: it remembers only the last "*" seen and, on a
// mismatch, lets that star take one more character. The time is at most
// O(len(pattern) * len(target)), however many stars the pattern has. Trying
// every split for every star, as a recursive matcher does, is exponential.
//
// Remembering one star is enough. Within a segment, the earliest match of the
// literals before the last star leaves the most room for the rest; across
// segments, no star can take a "/", so the separators line up one to one.
//
// Examples:
//   - "*.tokens" matches "verilog.tokens" but not "sub/verilog.tokens"
//   - "grammars/*" matches "grammars/verilog.tokens" but not "grammars/sub/x"
//   - "pre*mid*suf" matches "preXmidYsuf" but not "preX/Ymidsuf"
func matchGlob(pattern, target string) bool {
	p, t := 0, 0
	star := -1 // index of the last "*" in pattern, or -1
	taken := 0 // end of the run of target that star has absorbed
	for t < len(target) {
		switch {
		case p < len(pattern) && pattern[p] == '*':
			star, taken = p, t
			p++
		case p < len(pattern) && pattern[p] == target[t]:
			p++
			t++
		case star >= 0 && target[taken] != '/':
			taken++
			p, t = star+1, taken
		default:
			return false
		}
	}
	// The target is used up: only stars, matching nothing, may remain.
	for p < len(pattern) && pattern[p] == '*' {
		p++
	}
	return p == len(pattern)
}
