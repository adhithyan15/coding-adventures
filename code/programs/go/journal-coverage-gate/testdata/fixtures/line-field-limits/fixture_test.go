package fixture

import "testing"

func TestFieldValueAndLaterCall(t *testing.T) {
    calls := 0
    got := build(Limits{MaxEvents: 1 << 40}, func() uint64 { calls++; return 1 << 41 })
    if calls != 1 || got.MaxEvents != 1<<40 || got.MaxOperations != 1<<41 {
        t.Fatalf("calls=%d value=%+v", calls, got)
    }
}

func TestLaterFieldPanic(t *testing.T) {
    calls := 0
    const sentinel = "later-field"
    defer func() {
        if got := recover(); got != sentinel {
            t.Fatalf("panic=%v", got)
        }
        if calls != 1 {
            t.Fatalf("calls=%d", calls)
        }
    }()
    _ = build(Limits{MaxEvents: 1 << 40}, func() uint64 { calls++; panic(sentinel) })
}
