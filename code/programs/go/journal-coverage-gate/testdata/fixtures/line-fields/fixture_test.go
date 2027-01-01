package fixture

import (
    "reflect"
    "runtime"
    "testing"
)

func TestFieldValues(t *testing.T) {
    var order []int
    got := build(
        func() uint64 { order = append(order, 3); return 1 << 41 },
        &limits{MaxSentinel: 1 << 42},
        1 << 43,
        5,
    )
    want := limits{MaxBytes: frameLimit, MaxEvents: 1, MaxOperations: 1 << 41, MaxSentinel: 1 << 42, MaxRemaining: (1 << 43) - 5}
    if !reflect.DeepEqual(got, want) { t.Fatalf("got=%+v want=%+v", got, want) }
    if !reflect.DeepEqual(order, []int{3}) { t.Fatalf("order=%v", order) }
}

func TestSameLinePanicFrontier(t *testing.T) {
    var order []int
    var recovered any
    func() {
        defer func() { recovered = recover() }()
        _ = build(
            func() uint64 { order = append(order, 3); panic("field panic") },
            &limits{MaxSentinel: 1 << 42},
            1 << 43,
            5,
        )
    }()
    if recovered != "field panic" { t.Fatalf("panic=%T %v", recovered, recovered) }
    if !reflect.DeepEqual(order, []int{3}) { t.Fatalf("order=%v", order) }
}

func TestSelectorPanicFrontier(t *testing.T) {
    var order []int
    var recovered any
    func() {
        defer func() { recovered = recover() }()
        _ = build(
            func() uint64 { order = append(order, 3); return 1 << 41 },
            nil,
            1 << 43,
            5,
        )
    }()
    if _, ok := recovered.(runtime.Error); !ok { t.Fatalf("panic=%T %v", recovered, recovered) }
    if !reflect.DeepEqual(order, []int{3}) { t.Fatalf("order=%v", order) }
}
