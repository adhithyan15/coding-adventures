package actionkey

import (
	"bytes"
	"reflect"
	"strings"
	"testing"
)

// Exercise the full value contract without a vector loader or native provider.
// The corpus stays at Kiln's conformance boundary; these are direct API facts.
func fullAction() Action {
	host := "host identity"
	d := bytes.Repeat([]byte{7}, DigestLength)
	return Action{
		SemanticsVersion: 2, OS: "windows", Arch: "arm64", HostImageID: &host,
		Target: "pkg:example", Phase: PhaseTest, Recipe: []byte{0, 255},
		Inputs:   []FileEntry{{"a", KindFile, 1, d}, {"b", KindLink, 0, d}},
		Reads:    []FileEntry{{"c", KindFile, 0, d}},
		Consumed: []Consumed{{"a", PhaseBuild, d}, {"a", PhaseTest, d}, {"b", PhaseFetch, d}},
		Tools: []Tool{{"a", "", ToolAbsent, nil}, {"b", "1", ToolManaged, d},
			{"c", "image", ToolHost, []byte{255}}, {"d", "", ToolInRepo, d}},
		Env: []EnvVar{{"A", "", OriginEnv}, {"B", "passed", OriginPass}},
	}
}

func TestAllSectionsDoNotMutateCallerValues(t *testing.T) {
	a := fullAction()
	before := a.Clone()
	pre, err := Preimage(a)
	if err != nil {
		t.Fatal(err)
	}
	k, err := Key(a)
	if err != nil || k != KeyOfPreimage(pre) {
		t.Fatalf("key and preimage differ: %x %v", k, err)
	}
	if !reflect.DeepEqual(a, before) {
		t.Fatal("encoding changed caller-owned values")
	}
	// Caller mutation between synchronous calls is visible. Clone is explicit,
	// rather than a constructor silently taking ownership of borrowed slices.
	a.Recipe[0] = 1
	a.Inputs[0].Digest[0] = 8
	*a.HostImageID = "changed host"
	changed, err := Key(a)
	if err != nil || changed == k {
		t.Fatalf("changed caller facts were ignored: %v", err)
	}
	if retained, err := Key(before); err != nil || retained != k {
		t.Fatalf("clone did not retain the prior facts: %v", err)
	}
}

func TestCanonicalRefusalsAcrossSections(t *testing.T) {
	d := bytes.Repeat([]byte{7}, DigestLength)
	cases := []struct {
		name   string
		change func(*Action)
		want   string
	}{
		{"os", func(a *Action) { a.OS = "plan9" }, "unknown os"},
		{"arch", func(a *Action) { a.Arch = "mips" }, "unknown arch"},
		{"target UTF8", func(a *Action) { a.Target = "\xff" }, "target"},
		{"phase", func(a *Action) { a.Phase = "install" }, "unknown phase"},
		{"link exec", func(a *Action) { a.Inputs[1].Exec = 1 }, "link"},
		{"input digest", func(a *Action) { a.Inputs[0].Digest = d[:31] }, "32 bytes"},
		{"duplicate files", func(a *Action) { a.Inputs[1].Path = "a" }, "duplicate"},
		{"consumed digest", func(a *Action) { a.Consumed[0].Key = d[:31] }, "32 bytes"},
		{"duplicate consumed", func(a *Action) { a.Consumed[1].Phase = PhaseBuild }, "duplicate"},
		{"consumed target order", func(a *Action) { a.Consumed[0].Target = "z" }, "not sorted"},
		{"consumed phase order", func(a *Action) { a.Consumed[0].Phase = PhaseTest; a.Consumed[1].Phase = PhaseBuild }, "not sorted"},
		{"absent tool identity", func(a *Action) { a.Tools[0].Identity = d }, "empty identity"},
		{"managed tool identity", func(a *Action) { a.Tools[1].Identity = d[:31] }, "32 bytes"},
		{"in-repo tool identity", func(a *Action) { a.Tools[3].Identity = d[:31] }, "32 bytes"},
		{"unknown tool", func(a *Action) { a.Tools[0].Kind = 4 }, "unknown kind"},
		{"duplicate tool", func(a *Action) { a.Tools[1].Name = "a" }, "duplicate"},
		{"environment origin", func(a *Action) { a.Env[0].Origin = 2 }, "unknown origin"},
		{"duplicate environment", func(a *Action) { a.Env[1].Name = "A" }, "duplicate"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			a := fullAction().Clone()
			c.change(&a)
			if _, err := Preimage(a); err == nil || !strings.Contains(err.Error(), c.want) {
				t.Fatalf("got %v, want refusal containing %q", err, c.want)
			}
		})
	}
}

func TestSectionBoundariesCannotCollide(t *testing.T) {
	a, b := minimalAction(), minimalAction()
	a.Env = []EnvVar{{Name: "a,b", Value: "test"}}
	b.Env = []EnvVar{{Name: "a", Value: "b,test"}}
	ka, ea := Key(a)
	kb, eb := Key(b)
	if ea != nil || eb != nil || ka == kb {
		t.Fatalf("environment framing collided: %v %v", ea, eb)
	}
	a, b = minimalAction(), minimalAction()
	a.Tools = []Tool{{Name: "a,b", Version: "c", Kind: ToolAbsent}}
	b.Tools = []Tool{{Name: "a", Version: "b,c", Kind: ToolAbsent}}
	ka, ea = Key(a)
	kb, eb = Key(b)
	if ea != nil || eb != nil || ka == kb {
		t.Fatalf("tool name/version framing collided: %v %v", ea, eb)
	}
}

func TestSortedConsumedCopiesRowsAndBorrowsKeyBytes(t *testing.T) {
	key := []byte{1}
	rows := []Consumed{{"b", PhaseTest, key}, {"a", PhaseTest, key}, {"a", PhaseBuild, key}}
	got := SortedConsumed(rows)
	if rows[0].Target != "b" || got[0].Target != "a" || got[0].Phase != PhaseBuild || got[1].Phase != PhaseTest {
		t.Fatal("row sorting changed the argument or ignored phase order")
	}
	got[0].Target = "other"
	if rows[2].Target != "a" {
		t.Fatal("returned rows alias the input slice")
	}
	// This operation historically copies rows, not nested key byte slices.
	// Preserve that ownership contract instead of strengthening it on extraction.
	got[0].Key[0] = 2
	if key[0] != 2 {
		t.Fatal("SortedConsumed unexpectedly changed its shallow-copy contract")
	}
	if SortedConsumed(nil) != nil || SortedConsumed([]Consumed{}) != nil {
		t.Fatal("empty sorting changed its nil result")
	}
}
