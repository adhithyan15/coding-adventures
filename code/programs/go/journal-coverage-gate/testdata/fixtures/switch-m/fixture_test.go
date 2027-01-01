package fixture

import "testing"

func verifyKind(t *testing.T, kind Kind, want bool, wantCalls int) {
    t.Helper()
    calls := 0
    got := IsNilKind(Reader{value: kind, calls: &calls})
    if got != want || calls != wantCalls { t.Fatalf("got=%v calls=%d", got, calls) }
}
func TestFirstCase(t *testing.T) { verifyKind(t, KindChan, true, 1) }
func TestMiddleCase(t *testing.T) { verifyKind(t, KindMap, true, 1) }
func TestNoMatch(t *testing.T) { verifyKind(t, Kind(99), false, 1) }
