package fixture

import "testing"

func TestPackageInitializerDoesNotReachTests(t *testing.T) {
    t.Fatal("unreachable after package initializer panic")
}
