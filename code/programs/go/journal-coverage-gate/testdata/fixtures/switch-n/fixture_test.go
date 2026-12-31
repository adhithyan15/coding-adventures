package fixture

import "testing"

func callback(value Stage, calls *int) func() Stage { return func() Stage { *calls++; return value } }
func TestMatch(t *testing.T) { calls:=0; if !Matches(1,callback(1,&calls)) || calls!=1 { t.Fatalf("match/calls=%d",calls) } }
func TestNoMatch(t *testing.T) { calls:=0; if Matches(2,callback(1,&calls)) || calls!=1 { t.Fatalf("no match/calls=%d",calls) } }
