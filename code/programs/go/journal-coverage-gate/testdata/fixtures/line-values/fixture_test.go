package fixture

import "testing"

func sameTrace(got []string, want ...string) bool {
    if len(got) != len(want) {
        return false
    }
    for index := range want {
        if got[index] != want[index] {
            return false
        }
    }
    return true
}

func recoverValue(fn func()) (value any) {
    defer func() { value = recover() }()
    fn()
    return nil
}

func TestBuildLow(t *testing.T) {
    var trace []string
    got := Build(
        func() Count { trace = append(trace, "first"); return 5 },
        func() Count { trace = append(trace, "second"); return 9 },
    )
    if got == nil || got.First != 12 || got.Second != 17 {
        t.Fatalf("Build result = %#v", got)
    }
    if !sameTrace(trace, "first", "second") {
        t.Fatalf("callback trace = %v", trace)
    }
}

func TestBuildWide(t *testing.T) {
    var trace []string
    got := Build(
        func() Count { trace = append(trace, "first"); return Count(1 << 40) },
        func() Count { trace = append(trace, "second"); return Count(1 << 41) },
    )
    if got == nil || got.First != Count((uint64(1)<<40)+7) || got.Second != Count((uint64(1)<<41)+8) {
        t.Fatalf("wide Build result = %#v", got)
    }
    if !sameTrace(trace, "first", "second") {
        t.Fatalf("callback trace = %v", trace)
    }
}

func TestFirstCallbackPanic(t *testing.T) {
    sentinel := &struct{ label string }{label: "first"}
    var trace []string
    recovered := recoverValue(func() {
        Build(
            func() Count { trace = append(trace, "first"); panic(sentinel) },
            func() Count { trace = append(trace, "second"); return 9 },
        )
    })
    if recovered != sentinel {
        t.Fatalf("recovered value = %v, want local sentinel", recovered)
    }
    if !sameTrace(trace, "first") {
        t.Fatalf("callback trace = %v", trace)
    }
}

func TestSecondCallbackPanic(t *testing.T) {
    sentinel := &struct{ label string }{label: "second"}
    var trace []string
    recovered := recoverValue(func() {
        Build(
            func() Count { trace = append(trace, "first"); return Count(1 << 40) },
            func() Count { trace = append(trace, "second"); panic(sentinel) },
        )
    })
    if recovered != sentinel {
        t.Fatalf("recovered value = %v, want local sentinel", recovered)
    }
    if !sameTrace(trace, "first", "second") {
        t.Fatalf("callback trace = %v", trace)
    }
}
