package fixture

import "testing"

func TestCount(t *testing.T) {
 if Count([]NamedByte{1, 2}) != 3 { t.Fatal("bad count") }
}
