package historicalweb

import "testing"

func TestHWEB32InternalShellBoundaryHelpers(t *testing.T) {
	for _, test := range []struct {
		source string
		start  int
	}{
		{"", 0}, {"<TITLE>", -1}, {"<TITLE>", len("<TITLE>")}, {"x<TITLE>", 0}, {"<TI", 0}, {"<TITLE>", 0},
	} {
		event, end, ok := html2ShellTagAt(test.source, test.start)
		if test.source == "<TITLE>" && test.start == 0 {
			if !ok || event != html2ShellTITLEStart || end != len(test.source) {
				t.Errorf("tag parser result=(%d,%d,%t), expected TITLE start", event, end, ok)
			}
		} else if ok {
			t.Errorf("tag parser accepted source=%q start=%d", test.source, test.start)
		}
	}
	if got := (&HTML2DocumentShellError{Kind: HTML2DocumentShellInvalidTransition, Offset: 7}).Error(); got != "invalid shell transition at byte 7" {
		t.Errorf("error string = %q", got)
	}
}

func TestHWEB32InvalidStructuralStatesRejectEOF(t *testing.T) {
	for raw := uint8(9); ; raw++ {
		state := html2ShellState(raw)
		_, kind, accepted := html2ShellTransition(state, html2ShellEOF)
		if accepted || kind != HTML2DocumentShellInvalidTransition {
			t.Errorf("state %d EOF = (%q, accepted=%t), want invalid transition", raw, kind, accepted)
		}
		if raw == 255 {
			break
		}
	}
}
