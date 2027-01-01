package fixture

import "testing"

var _covSwitchTag1 int

func TestHygieneMatch(t *testing.T) {
    if _covSwitchTag1 != 0 || !Choose(1) { t.Fatal("match or fixture identifier failed") }
}
func TestHygieneMiss(t *testing.T) {
    if _covSwitchTag1 != 0 || Choose(2) { t.Fatal("miss or fixture identifier failed") }
}
