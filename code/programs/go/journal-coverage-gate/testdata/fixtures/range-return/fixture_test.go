package fixture
import "testing"
func TestEmpty(t *testing.T) { if got := First(nil); got != -1 { t.Fatalf("got %d", got) } }
func TestEarlyReturn(t *testing.T) { if got := First([]byte{9}); got != 9 { t.Fatalf("got %d", got) } }
