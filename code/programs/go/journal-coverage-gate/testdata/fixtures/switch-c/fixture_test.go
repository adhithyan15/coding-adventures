package fixture

import "testing"

func TestSeven(t *testing.T) { if !Matches(7) { t.Fatal("7 should match") } }
func TestNine(t *testing.T) { if !Matches(9) { t.Fatal("9 should match") } }
func TestEleven(t *testing.T) { if Matches(11) { t.Fatal("11 should not match") } }
