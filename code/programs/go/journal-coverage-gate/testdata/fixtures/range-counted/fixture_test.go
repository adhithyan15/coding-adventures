package fixture
import "testing"
func TestEmpty(t *testing.T) { calls := 0; if got := SumCounted(nil, &calls); got != 0 || calls != 1 { t.Fatalf("got=%d calls=%d", got, calls) } }
func TestTwoValues(t *testing.T) { calls := 0; if got := SumCounted([]byte{2, 3}, &calls); got != 6 || calls != 1 { t.Fatalf("got=%d calls=%d", got, calls) } }
