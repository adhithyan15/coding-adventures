package fixture
import "testing"
func TestBodyPanic(t *testing.T) {
    defer func() { if got := recover(); got != byte(7) { t.Fatalf("panic=%#v", got) } }()
    PanicBody([]byte{7})
    t.Fatal("PanicBody returned")
}
