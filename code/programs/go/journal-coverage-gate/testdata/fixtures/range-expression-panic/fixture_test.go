package fixture
import "testing"
func TestRangeExpressionPanic(t *testing.T) {
    defer func() { if got := recover(); got != "range" { t.Fatalf("panic=%#v", got) } }()
    PanicRange()
    t.Fatal("PanicRange returned")
}
