package fixture

import "testing"

func TestPackageInitializersCompleteBeforeTests(t *testing.T) {
    if initCalls != 1 {
        t.Fatalf("initializer calls = %d, want 1", initCalls)
    }
    if initializedError == nil {
        t.Fatal("initialized error is nil")
    }
    if got := initializedError.Error(); got != packageMessage {
        t.Fatalf("initialized error = %q, want %q", got, packageMessage)
    }
}
