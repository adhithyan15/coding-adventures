package fixture
import "testing"
func TestEmpty(t *testing.T) { if got := Sum(nil, true); got != 0 { t.Fatalf("got %d", got) } }
func TestOneTrue(t *testing.T) { if got := Sum([]byte{2}, true); got != 3 { t.Fatalf("got %d", got) } }
func TestOneFalse(t *testing.T) { if got := Sum([]byte{2}, false); got != 2 { t.Fatalf("got %d", got) } }
