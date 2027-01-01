package fixture

import "testing"

func TestRun(t *testing.T) {
    got := run(1, 2)
    if got.A != 1 || got.B != 2 { t.Fatalf("got=%+v", got) }
}
