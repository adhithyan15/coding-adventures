package guard

import "testing"

// unquote's fallback cannot be reached through the parser, which only hands
// over literals that are already valid; reach it directly.
func TestUnquoteFallsBackToTheRawSpelling(t *testing.T) {
	if got := unquote(`"ok"`); got != "ok" {
		t.Errorf("unquote = %q", got)
	}
	if got := unquote(`"bad \q"`); got != `"bad \q"` {
		t.Errorf("fallback = %q", got)
	}
}
