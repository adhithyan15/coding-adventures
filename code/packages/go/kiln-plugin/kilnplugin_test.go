package kilnplugin

import "testing"

func TestContainsAndFail(t *testing.T) {
	f := FileList{"a", "b"}
	if !f.Contains("b") || f.Contains("c") {
		t.Fatal("Contains is wrong")
	}
	v := Verdict{Passed: true}
	v.Fail("code", "why")
	if v.Passed || len(v.Failures) != 1 || v.Failures[0] != (Failure{"code", "why"}) {
		t.Fatalf("%+v", v)
	}
}
