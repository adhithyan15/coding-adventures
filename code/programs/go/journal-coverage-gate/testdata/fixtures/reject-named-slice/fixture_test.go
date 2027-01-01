package fixture

import "testing"

func TestCount(t *testing.T) {
 if Count(ByteValues{1, 2}) != 3 { t.Fatal("bad count") }
}
