package actionkey

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"strings"
	"testing"
)

func minimalAction() Action {
	return Action{OS: "linux", Arch: "x64", Target: "t", Phase: PhaseBuild, Recipe: []byte("r")}
}

func mustHex(t *testing.T, s string) []byte {
	t.Helper()
	b, err := hex.DecodeString(strings.ReplaceAll(s, " ", ""))
	if err != nil {
		t.Fatal(err)
	}
	return b
}

func TestBuildingBlocks(t *testing.T) {
	if got := putU8(nil, 1); !bytes.Equal(got, []byte{1}) {
		t.Errorf("u8: %x", got)
	}
	if got := hex.EncodeToString(putU64(nil, 3)); got != "0000000000000003" {
		t.Errorf("u64: %s", got)
	}
	if got := hex.EncodeToString(putBytes(nil, []byte("hi"))); got != "00000000000000026869" {
		t.Errorf("bytes: %s", got)
	}
	if got := hex.EncodeToString(putStr(nil, "é")); got != "0000000000000002c3a9" {
		t.Errorf("str: %s", got)
	}
	if got := hex.EncodeToString(putU64(nil, 0)); got != "0000000000000000" { // list([])
		t.Errorf("empty list: %s", got)
	}
	if got := hex.EncodeToString(putU64(nil, 1<<40)); got != "0000010000000000" {
		t.Errorf("u64 big: %s", got)
	}
}

// TestMinimalActionByHand writes the preimage of the minimal action as
// explicit byte literals, independent of the encoder, so the golden vectors
// are not purely self-referential.
func TestMinimalActionByHand(t *testing.T) {
	want := mustHex(t, ""+
		"0000000000000008 6b696c6e2d6b6579"+ // str("kiln-key")
		"0000000000000001"+ // schema 1
		"0000000000000000"+ // semantics 0
		"0000000000000008 706c6174666f726d"+ // "platform"
		"0000000000000005 6c696e7578"+ // "linux"
		"0000000000000003 783634"+ // "x64"
		"0000000000000004 686f7374 00"+ // "host", tag 0
		"0000000000000006 616374696f6e"+ // "action"
		"0000000000000001 74"+ // target "t"
		"0000000000000005 6275696c64"+ // phase "build"
		"0000000000000006 726563697065"+ // "recipe"
		"0000000000000001 72"+ // bytes("r")
		"0000000000000006 696e70757473 0000000000000000"+ // "inputs", empty
		"0000000000000005 7265616473 0000000000000000"+ // "reads", empty
		"0000000000000008 636f6e73756d6564 0000000000000000"+ // "consumed", empty
		"0000000000000005 746f6f6c73 0000000000000000"+ // "tools", empty
		"0000000000000003 656e76 0000000000000000") // "env", empty
	a := minimalAction()
	got, err := Preimage(a)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(got, want) {
		t.Fatalf("preimage\n got  %x\n want %x", got, want)
	}
	k, _ := Key(a)
	if len(Hex(k)) != 64 || Hex(k) != strings.ToLower(Hex(k)) {
		t.Errorf("Hex: %s", Hex(k))
	}
}

func TestLegacyRecipe(t *testing.T) {
	want := mustHex(t, "000000000000000c 6c65676163792d7368656c6c"+ // "legacy-shell"
		"0000000000000001"+
		"0000000000000005 4255494c44"+ // "BUILD"
		"0000000000000002 6162")
	if got := LegacyRecipe([]byte("ab"), nil); !bytes.Equal(got, want) {
		t.Errorf("without windows: %x", got)
	}
	with := LegacyRecipe([]byte("ab"), []byte{})
	if !bytes.Contains(with, []byte("BUILD_windows")) || with[8+12+7] != 2 {
		t.Errorf("with empty windows file must be included with count 2: %x", with)
	}
	if bytes.Equal(with, LegacyRecipe([]byte("ab"), nil)) {
		t.Error("absent and empty BUILD_windows must differ")
	}
}

func TestKeyIsDeterministicAndVersioned(t *testing.T) {
	a := minimalAction()
	k1, _ := Key(a)
	k2, _ := Key(a)
	if k1 != k2 {
		t.Error("not deterministic")
	}
	a.SemanticsVersion = 1
	k3, _ := Key(a)
	if k3 == k1 {
		t.Error("semantics version must change the key")
	}
}

func TestBackslashIsOrdinaryByte(t *testing.T) {
	if err := checkPath(`a\b`); err != nil {
		t.Errorf("backslash should be an ordinary byte: %v", err)
	}
}

func TestCheckPath(t *testing.T) {
	for _, p := range []string{"a", "a/b", "a.b/c..d", ".hidden", "é/日本"} {
		if err := checkPath(p); err != nil {
			t.Errorf("%q rejected: %v", p, err)
		}
	}
	for _, p := range []string{"", "/a", "a/", "a//b", "./a", "a/.", "..", "a/../b", "a\xffb"} {
		if err := checkPath(p); err == nil {
			t.Errorf("%q accepted", p)
		}
	}
}

func TestValidateErrors(t *testing.T) {
	bad := "\xff"
	cases := map[string]struct {
		fix  func(a *Action)
		want string
	}{
		"host-utf8":     {fix: func(a *Action) { a.HostImageID = &bad }, want: "host image id"},
		"tool-name":     {fix: func(a *Action) { a.Tools = []Tool{{Name: bad, Kind: 0}} }, want: "tool name"},
		"tool-version":  {fix: func(a *Action) { a.Tools = []Tool{{Name: "x", Version: bad, Kind: 0}} }, want: "tool version"},
		"env-name":      {fix: func(a *Action) { a.Env = []EnvVar{{Name: bad}} }, want: "env name"},
		"env-value":     {fix: func(a *Action) { a.Env = []EnvVar{{Name: "x", Value: bad}} }, want: "env value"},
		"consumed-utf8": {fix: func(a *Action) { a.Consumed = []Consumed{{Target: bad, Phase: "build", Key: make([]byte, 32)}} }, want: "consumed target"},
		"path-utf8":     {fix: func(a *Action) { a.Inputs = []FileEntry{{Path: bad, Kind: 1, Digest: make([]byte, 32)}} }, want: "path"},
		"exec-2":        {fix: func(a *Action) { a.Reads = []FileEntry{{Path: "a", Kind: 1, Exec: 2, Digest: make([]byte, 32)}} }, want: "exec must be"},
		"consumed-phase": {fix: func(a *Action) {
			a.Consumed = []Consumed{{Target: "a", Phase: "x", Key: make([]byte, 32)}}
		}, want: "unknown phase"},
		"reads-bad-kind": {fix: func(a *Action) { a.Reads = []FileEntry{{Path: "a", Kind: 0, Digest: make([]byte, 32)}} }, want: "unknown kind"},
		"unsorted-reads": {fix: func(a *Action) {
			a.Reads = []FileEntry{{Path: "b", Kind: 1, Digest: make([]byte, 32)}, {Path: "a", Kind: 1, Digest: make([]byte, 32)}}
		}, want: "not sorted"},
		"unsorted-env":    {fix: func(a *Action) { a.Env = []EnvVar{{Name: "b"}, {Name: "a"}} }, want: "not sorted"},
		"bad-hex-handled": {fix: func(a *Action) {}, want: ""},
	}
	for name, c := range cases {
		a := minimalAction()
		c.fix(&a)
		_, err := Preimage(a)
		if c.want == "" {
			if err != nil {
				t.Errorf("%s: %v", name, err)
			}
			continue
		}
		if err == nil || !strings.Contains(err.Error(), c.want) {
			t.Errorf("%s: got %v, want %q", name, err, c.want)
		}
	}
	if _, err := Key(Action{OS: "x"}); err == nil {
		t.Error("Key must propagate validation errors")
	}
}

func TestValidatePath(t *testing.T) {
	if err := ValidatePath("src/a.go"); err != nil {
		t.Fatal(err)
	}
	if err := ValidatePath("../a"); err == nil {
		t.Fatal("expected error")
	}
}

func TestLegacyRecipeFilesMatchesLegacyRecipe(t *testing.T) {
	b, w := []byte("build\n"), []byte("win\r\n")
	got, err := LegacyRecipeFiles([]NamedFile{{"BUILD", b}, {"BUILD_windows", w}})
	if err != nil || !bytes.Equal(got, LegacyRecipe(b, w)) {
		t.Errorf("two files: %x %v", got, err)
	}
	got, err = LegacyRecipeFiles([]NamedFile{{"BUILD", b}})
	if err != nil || !bytes.Equal(got, LegacyRecipe(b, nil)) {
		t.Errorf("build only: %x %v", got, err)
	}
	other, _ := LegacyRecipeFiles([]NamedFile{{"BUILD_linux", b}})
	if bytes.Equal(other, got) {
		t.Error("file name must be part of the recipe")
	}
}

func TestLegacyRecipeFilesRefusals(t *testing.T) {
	c := []byte("x")
	cases := map[string][]NamedFile{
		"empty list":     nil,
		"empty name":     {{"", c}},
		"invalid utf8":   {{"B\xff", c}},
		"slash":          {{"a/BUILD", c}},
		"backslash":      {{"a\\BUILD", c}},
		"duplicate name": {{"BUILD", c}, {"BUILD", c}},
	}
	for name, files := range cases {
		if _, err := LegacyRecipeFiles(files); err == nil {
			t.Errorf("%s: expected error", name)
		}
	}
}

func TestSectionDigests(t *testing.T) {
	d := bytes.Repeat([]byte{7}, 32)
	es := []FileEntry{{Path: "a", Kind: KindFile, Digest: d}, {Path: "b", Kind: KindLink, Digest: d}}
	want := sha256.Sum256(putFiles(nil, "inputs", es))
	got, err := FilesDigest("inputs", es)
	if err != nil || got != want {
		t.Fatalf("FilesDigest = %x, %v", got, err)
	}
	if r, _ := FilesDigest("reads", es); r == got {
		t.Fatal("section name must be part of the digest")
	}
	if _, err := FilesDigest("tools", es); err == nil {
		t.Fatal("unknown section accepted")
	}
	if _, err := FilesDigest("inputs", []FileEntry{es[1], es[0]}); err == nil {
		t.Fatal("unsorted accepted")
	}
	cs := []Consumed{{Target: "pkg:a", Phase: PhaseBuild, Key: d}}
	cd, err := ConsumedDigest(cs)
	if err != nil || cd != sha256.Sum256(putConsumed(nil, cs)) {
		t.Fatalf("ConsumedDigest = %x, %v", cd, err)
	}
	if _, err := ConsumedDigest([]Consumed{{Target: "x", Phase: "nope", Key: d}}); err == nil {
		t.Fatal("bad phase accepted")
	}
}

func TestToolsAndEnvDigests(t *testing.T) {
	ts := []Tool{{Name: "a", Version: "1", Kind: ToolHost, Identity: []byte("1")}, {Name: "b", Version: "image", Kind: ToolHost, Identity: []byte("img")}}
	td, err := ToolsDigest(ts)
	if err != nil || td != sha256.Sum256(putTools(nil, ts)) {
		t.Fatalf("ToolsDigest = %x, %v", td, err)
	}
	if _, err := ToolsDigest([]Tool{ts[1], ts[0]}); err == nil {
		t.Fatal("unsorted tools accepted")
	}
	es := []EnvVar{{Name: "A", Value: "1"}, {Name: "B", Value: ""}}
	ed, err := EnvDigest(es)
	if err != nil || ed != sha256.Sum256(putEnv(nil, es)) {
		t.Fatalf("EnvDigest = %x, %v", ed, err)
	}
	if ed == td {
		t.Fatal("sections must not collide")
	}
	if _, err := EnvDigest([]EnvVar{es[1], es[0]}); err == nil {
		t.Fatal("unsorted env accepted")
	}
	// The digests are the sections of the full preimage, byte for byte.
	pre, err := Preimage(Action{OS: "linux", Arch: "x64", Target: "t", Phase: PhaseTest, Tools: ts, Env: es})
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.HasSuffix(pre, append(putTools(nil, ts), putEnv(nil, es)...)) {
		t.Fatal("tools and env are not the tail of the preimage")
	}
}
