package fixture

import "testing"

func TestTuple(t *testing.T) {
    if Use() != 3 {
        t.Fatal("tuple result")
    }
}
