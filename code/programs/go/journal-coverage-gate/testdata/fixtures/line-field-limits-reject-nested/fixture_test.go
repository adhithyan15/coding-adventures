package fixture

import "testing"

func TestRun(t *testing.T) {
    got := build(sessionState{limits: Limits{MaxEvents: 1}}, func() uint64 { return 2 })
    if got.MaxEvents != 1 || got.MaxOperations != 2 {
        t.Fatalf("got=%+v", got)
    }
}
