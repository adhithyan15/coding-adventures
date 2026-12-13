package key

import (
	"io"
	"os"
	"runtime"
	"strings"
	"testing"
)

func mustKey(t *testing.T, j ActionJSON) string {
	t.Helper()
	a, err := j.ToAction()
	if err != nil {
		t.Fatal(err)
	}
	k, err := Key(a)
	if err != nil {
		t.Fatal(err)
	}
	return Hex(k)
}

func TestCollisionPairsDiffer(t *testing.T) {
	d := validDefs()
	byName := map[string]ActionJSON{}
	for _, v := range d {
		byName[v.name] = v.action
	}
	for _, pair := range [][2]string{
		{"collision-env-a", "collision-env-b"},
		{"collision-target-a", "collision-target-b"},
		{"host-absent", "host-present"},
		{"legacy-build-only", "legacy-build-and-windows"},
	} {
		if mustKey(t, byName[pair[0]]) == mustKey(t, byName[pair[1]]) {
			t.Errorf("%v produce the same key", pair)
		}
	}
	// Tools: name/version boundary.
	x := with(func(a *ActionJSON) { a.Tools = []ToolJSON{{"a,b", "c", 0, ""}} })
	y := with(func(a *ActionJSON) { a.Tools = []ToolJSON{{"a", "b,c", 0, ""}} })
	if mustKey(t, x) == mustKey(t, y) {
		t.Error("tool name/version boundary collides")
	}
}

func TestToActionBadHex(t *testing.T) {
	zz := "zz"
	for name, j := range map[string]ActionJSON{
		"target":   with(func(a *ActionJSON) { a.TargetHex = zz }),
		"recipe":   with(func(a *ActionJSON) { a.RecipeHex = zz }),
		"inputs":   with(func(a *ActionJSON) { a.Inputs = []FileJSON{{"a", 1, 0, zz}} }),
		"reads":    with(func(a *ActionJSON) { a.Reads = []FileJSON{{"a", 1, 0, zz}} }),
		"consumed": with(func(a *ActionJSON) { a.Consumed = []ConsumedJSON{{"a", "build", zz}} }),
		"tools":    with(func(a *ActionJSON) { a.Tools = []ToolJSON{{"a", "1", 2, zz}} }),
	} {
		if _, err := j.ToAction(); err == nil {
			t.Errorf("%s: bad hex accepted", name)
		}
	}
}

func TestGoldenFileRoundTrips(t *testing.T) {
	data, err := os.ReadFile(vectorPath)
	if err != nil {
		t.Fatal(err)
	}
	vf, err := ParseVectors(data)
	if err != nil {
		t.Fatal(err)
	}
	if fails := vf.Verify(); len(fails) != 0 {
		t.Fatalf("%s", strings.Join(fails, "\n"))
	}
	// The committed file must equal what the definitions generate.
	gen := buildVectorFile(t)
	if len(gen.Valid) != len(vf.Valid) || len(gen.Invalid) != len(vf.Invalid) {
		t.Fatalf("file is stale: regenerate with -update")
	}
	for i, v := range gen.Valid {
		if v.KeyHex != vf.Valid[i].KeyHex {
			t.Errorf("%s: stale key in file", v.Name)
		}
	}
	// Spec 6 coverage: names that must be present.
	have := map[string]bool{}
	for _, v := range vf.Valid {
		have[v.Name] = true
	}
	for _, n := range []string{"minimal", "collision-env-a", "unicode-and-byte-order", "link-and-exec",
		"tools-every-kind", "host-absent", "host-present", "legacy-build-only", "legacy-build-and-windows"} {
		if !have[n] {
			t.Errorf("missing vector %s", n)
		}
	}
}

func TestVerifyDetectsProblems(t *testing.T) {
	data, _ := os.ReadFile(vectorPath)
	fresh := func() VectorFile { vf, _ := ParseVectors(data); return vf }

	vf := fresh()
	vf.Valid[0].KeyHex = strings.Repeat("0", 64)
	vf.Valid[1].PreimageHex = "00"
	vf.Invalid[0].Error = "no such text"
	vf.Invalid[1].Action = with(func(a *ActionJSON) {}) // valid action in invalid list
	vf.Valid[2].Action.RecipeHex = "zz"
	vf.Invalid[2].Action.Target, vf.Invalid[2].Action.TargetHex = "", "zz"
	vf.Valid[3].Action.OS = "plan9"
	out := strings.Join(vf.Verify(), "\n")
	for _, w := range []string{"key mismatch", "preimage mismatch", "does not contain", "accepted but must be refused", "recipe_hex", "target_hex", "unexpected error"} {
		if !strings.Contains(out, w) {
			t.Errorf("Verify output missing %q:\n%s", w, out)
		}
	}
	if len((VectorFile{}).Verify()) == 0 {
		t.Error("empty file must fail")
	}
}

func TestParseVectorsErrors(t *testing.T) {
	for name, s := range map[string]string{
		"garbage":       "{",
		"unknown-field": `{"schema_version":1,"bogus":1}`,
		"wrong-schema":  `{"schema_version":2}`,
	} {
		if _, err := ParseVectors([]byte(s)); err == nil {
			t.Errorf("%s accepted", name)
		}
	}
}

func TestParseVectorsTrailingData(t *testing.T) {
	for name, s := range map[string]string{
		"second-document": `{"schema_version":1} {"schema_version":1}`,
		"garbage-after":   `{"schema_version":1} x`,
	} {
		_, err := ParseVectors([]byte(s))
		if err == nil || !strings.Contains(err.Error(), "trailing data after vector document") {
			t.Errorf("%s: %v", name, err)
		}
	}
	// Trailing whitespace is not data.
	if _, err := ParseVectors([]byte("{\"schema_version\":1}\n\n")); err != nil {
		t.Errorf("trailing whitespace refused: %v", err)
	}
}

func TestVerifyRejectsEmptyErrorExpectation(t *testing.T) {
	data, _ := os.ReadFile(vectorPath)
	vf, _ := ParseVectors(data)
	vf.Invalid[0].Error = ""
	out := strings.Join(vf.Verify(), "\n")
	if !strings.Contains(out, `empty "error" field`) {
		t.Errorf("empty error accepted:\n%s", out)
	}
}

func TestTargetAndTargetHexTogetherRefused(t *testing.T) {
	j := with(func(a *ActionJSON) {})
	j.Target = "t"
	j.TargetHex = "74"
	if _, err := j.ToAction(); err == nil || !strings.Contains(err.Error(), "not both") {
		t.Errorf("both target fields accepted: %v", err)
	}
}

func TestRequireRegularStatError(t *testing.T) {
	f, err := os.Open(os.Args[0])
	if err != nil {
		t.Fatal(err)
	}
	f.Close() // Stat on a closed file fails.
	if requireRegular(f) == nil {
		t.Error("closed file accepted")
	}
}

type failingReader struct{}

func (failingReader) Read([]byte) (int, error) { return 0, os.ErrClosed }

func TestReadLimited(t *testing.T) {
	if _, err := readLimited(failingReader{}, 10); err == nil {
		t.Error("read error swallowed")
	}
	// A reader longer than the production cap is refused without a big file.
	big := io.LimitReader(zeroReader{}, MaxVectorFileBytes+10)
	if _, err := readLimited(big, MaxVectorFileBytes); err == nil || !strings.Contains(err.Error(), "larger than") {
		t.Errorf("oversized input accepted: %v", err)
	}
}

type zeroReader struct{}

func (zeroReader) Read(p []byte) (int, error) { clear(p); return len(p), nil }

func TestReadVectorFile(t *testing.T) {
	dir := t.TempDir()
	if _, err := ReadVectorFile(dir); err == nil || !strings.Contains(err.Error(), "not a regular file") {
		t.Errorf("directory accepted: %v", err)
	}
	if _, err := ReadVectorFile(dir + "/missing"); err == nil {
		t.Error("missing file accepted")
	}
	p := dir + "/v.json"
	if err := os.WriteFile(p, []byte("12345"), 0o644); err != nil {
		t.Fatal(err)
	}
	if b, err := readVectorFile(p, 5); err != nil || string(b) != "12345" {
		t.Errorf("exactly-at-limit refused: %q %v", b, err)
	}
	if _, err := readVectorFile(p, 4); err == nil || !strings.Contains(err.Error(), "larger than") {
		t.Errorf("over-limit accepted: %v", err)
	}
	if b, err := ReadVectorFile(p); err != nil || len(b) != 5 {
		t.Errorf("production read: %q %v", b, err)
	}
	if MaxVectorFileBytes != 16<<20 {
		t.Error("production limit must stay 16 MiB")
	}
	// Unreadable file: stat succeeds, open fails. Skipped on Windows, where
	// mode 0o000 only sets the read-only attribute and os.Getuid() returns -1.
	if runtime.GOOS != "windows" && os.Getuid() != 0 {
		q := dir + "/noread.json"
		os.WriteFile(q, []byte("x"), 0o000)
		if _, err := ReadVectorFile(q); err == nil {
			t.Error("unreadable file accepted")
		}
	}
}
