package fixture
import "testing"
func TestEmpty(t *testing.T) { if got := CaptureFresh(nil); len(got) != 0 { t.Fatalf("got %d", len(got)) } }
func TestFreshThenRead(t *testing.T) {
    got := CaptureFresh([]Event{{Weight: 1}, {Weight: 2}})
    if len(got) != 2 || got[0].Address == got[1].Address || got[0].Address.Weight != 1 || got[1].Address.Weight != 2 { t.Fatalf("addresses: %#v", got) }
    if got[0].Read() != 1 || got[1].Read() != 2 { t.Fatalf("closures: %#v", got) }
}
