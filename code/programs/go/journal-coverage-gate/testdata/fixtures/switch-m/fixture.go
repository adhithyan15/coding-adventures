package fixture

type Kind int
const (
    KindChan Kind = iota
    KindFunc
    KindInterface
    KindMap
    KindPointer
    KindSlice
    KindUnsafePointer
)
type Reader struct { value Kind; calls *int }
func (r Reader) Kind() Kind { *r.calls = *r.calls + 1; return r.value }
func IsNilKind(reflected Reader) bool {
    switch reflected.Kind() {
    case KindChan, KindFunc, KindInterface, KindMap, KindPointer, KindSlice, KindUnsafePointer:
        return true
    default:
        return false
    }
}
