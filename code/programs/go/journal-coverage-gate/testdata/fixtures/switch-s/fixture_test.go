package fixture

import "testing"

func callback(name string, value Stage, trace *[]string) func() Stage {
	return func() Stage { *trace = append(*trace, name); return value }
}
func panicCallback(name, message string, trace *[]string) func() Stage {
	return func() Stage { *trace = append(*trace, name); panic(message) }
}
func checkTrace(t *testing.T, got, want []string) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("trace=%v want %v", got, want)
	}
	for i := range want {
		if got[i] != want[i] {
			t.Fatalf("trace=%v want %v", got, want)
		}
	}
}
func TestFirstMatchNoBreak(t *testing.T) {
	trace := []string{}
	got := Choose(Lower{Stage: 1}, callback("first", 1, &trace), callback("second", 2, &trace), callback("third", 3, &trace), false)
	if got != 10 {
		t.Fatalf("result=%d want 10", got)
	}
	checkTrace(t, trace, []string{"first"})
}
func TestFirstMatchBreak(t *testing.T) {
	trace := []string{}
	got := Choose(Lower{Stage: 1}, callback("first", 1, &trace), callback("second", 2, &trace), callback("third", 3, &trace), true)
	if got != 0 {
		t.Fatalf("result=%d want 0 after break", got)
	}
	checkTrace(t, trace, []string{"first"})
}
func TestSecondMatch(t *testing.T) {
	trace := []string{}
	got := Choose(Lower{Stage: 2}, callback("first", 1, &trace), callback("second", 2, &trace), callback("third", 3, &trace), false)
	if got != 10 {
		t.Fatalf("result=%d want 10", got)
	}
	checkTrace(t, trace, []string{"first", "second"})
}
func TestThirdMatch(t *testing.T) {
	trace := []string{}
	got := Choose(Lower{Stage: 3}, callback("first", 1, &trace), callback("second", 2, &trace), callback("third", 3, &trace), false)
	if got != 30 {
		t.Fatalf("result=%d want 30", got)
	}
	checkTrace(t, trace, []string{"first", "second", "third"})
}
func TestDefault(t *testing.T) {
	trace := []string{}
	got := Choose(Lower{Stage: 9}, callback("first", 1, &trace), callback("second", 2, &trace), callback("third", 3, &trace), false)
	if got != 0 {
		t.Fatalf("result=%d want 0", got)
	}
	checkTrace(t, trace, []string{"first", "second", "third"})
}
func assertPanicTrace(t *testing.T, wantPanic string, got *[]string, want []string) {
	t.Helper()
	if gotPanic := recover(); gotPanic != wantPanic {
		t.Fatalf("panic=%v want %q", gotPanic, wantPanic)
	}
	checkTrace(t, *got, want)
}
func TestFirstPanic(t *testing.T) {
	trace := []string{}
	defer assertPanicTrace(t, "first", &trace, []string{"first"})
	_ = Choose(Lower{Stage: 1}, panicCallback("first", "first", &trace), callback("second", 2, &trace), callback("third", 3, &trace), false)
}
func TestSecondPanic(t *testing.T) {
	trace := []string{}
	defer assertPanicTrace(t, "second", &trace, []string{"first", "second"})
	_ = Choose(Lower{Stage: 2}, callback("first", 1, &trace), panicCallback("second", "second", &trace), callback("third", 3, &trace), false)
}
func TestThirdPanic(t *testing.T) {
	trace := []string{}
	defer assertPanicTrace(t, "third", &trace, []string{"first", "second", "third"})
	_ = Choose(Lower{Stage: 3}, callback("first", 1, &trace), callback("second", 2, &trace), panicCallback("third", "third", &trace), false)
}
