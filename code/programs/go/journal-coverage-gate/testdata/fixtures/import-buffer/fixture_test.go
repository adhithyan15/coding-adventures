package fixture

import "testing"

func TestImportedBufferValue(t *testing.T) {
	calls := 0
	if got := length(func() string { calls++; return "x" }); got != 1 {
		t.Fatalf("length = %d, want 1", got)
	}
	if calls != 1 {
		t.Fatalf("seed calls = %d, want 1", calls)
	}
}

func TestImportedBufferArgumentPanic(t *testing.T) {
	const want = "seed panic"
	calls := 0
	deferred := false
	func() {
		defer func() {
			if got := recover(); got != want {
				t.Fatalf("panic = %#v, want %#v", got, want)
			}
			deferred = true
		}()
		_ = length(func() string { calls++; panic(want) })
	}()
	if calls != 1 {
		t.Fatalf("panic seed calls = %d, want 1", calls)
	}
	if !deferred {
		t.Fatal("panic handler did not run")
	}
}
