package actionkey

import (
	"crypto/sha256"
	"encoding/hex"
	"strings"
	"testing"
)

func h32(b ...byte) [32]byte { return sha256.Sum256(b) }

// The four state digests are pinned by hand to explicit byte strings, so the
// vectors are not the only thing standing between a refactor and a changed tag.
func TestStateDigestsByHand(t *testing.T) {
	content := sha256.Sum256([]byte("c"))
	link, err := LinkDigest("t")
	if err != nil {
		t.Fatal(err)
	}
	for _, c := range []struct {
		name string
		got  [32]byte
		pre  []byte
	}{
		{"absent", AbsentDigest(), []byte{0}},
		{"directory", DirectoryDigest(), []byte{1}},
		{"file", FileDigest(false, content), append([]byte{2, 0}, content[:]...)},
		{"exec file", FileDigest(true, content), append([]byte{2, 1}, content[:]...)},
		{"link", link, []byte{3, 0, 0, 0, 0, 0, 0, 0, 1, 't'}},
	} {
		if want := sha256.Sum256(c.pre); c.got != want {
			t.Errorf("%s: got %x want %x", c.name, c.got, want)
		}
	}
	seen := map[[32]byte]string{}
	for n, d := range map[string][32]byte{
		"absent": AbsentDigest(), "dir": DirectoryDigest(), "file": FileDigest(false, content),
		"exec": FileDigest(true, content), "link": link, "missing": MissingPackageDigest(),
	} {
		if o, dup := seen[d]; dup {
			t.Errorf("%s and %s share a digest", n, o)
		}
		seen[d] = n
	}
}

func TestLinkDigestRefusesInvalidUTF8(t *testing.T) {
	if _, err := LinkDigest("a\xffb"); err == nil || !strings.Contains(err.Error(), "UTF-8") {
		t.Fatalf("got %v", err)
	}
}

func TestMissingPackageDigestByHand(t *testing.T) {
	want := sha256.Sum256(append([]byte{0, 0, 0, 0, 0, 0, 0, 20}, "kiln-missing-package"...))
	if MissingPackageDigest() != want {
		t.Fatal("missing-package digest is not SHA-256(str(\"kiln-missing-package\"))")
	}
}

func TestListingDigest(t *testing.T) {
	d, err := ListingDigest([]ListingEntry{{"B", ListFile}, {"a", ListDir}})
	if err != nil {
		t.Fatal(err)
	}
	want := sha256.Sum256([]byte("\x10\x00\x00\x00\x00\x00\x00\x00\x02" +
		"\x00\x00\x00\x00\x00\x00\x00\x01B\x01" + "\x00\x00\x00\x00\x00\x00\x00\x01a\x03"))
	if d != want {
		t.Fatalf("got %x want %x", d, want)
	}
	notDir := NotDirectoryListingDigest()
	if notDir != sha256.Sum256([]byte{0x11}) {
		t.Fatal("not-a-directory digest is not SHA-256(11)")
	}
	// Tagged: no listing equals the not-a-directory digest or any state digest.
	for _, o := range [][32]byte{notDir, AbsentDigest(), DirectoryDigest(), MissingPackageDigest()} {
		if d == o {
			t.Fatal("listing digest collides with a tagged digest")
		}
	}
	if notDir == AbsentDigest() {
		t.Fatal("not-a-directory listing equals the absent state")
	}
	if _, err := ListingDigest(nil); err == nil {
		t.Fatal("a tracked directory with no children was accepted")
	}
	// A kind change and a name change both move the digest.
	k, _ := ListingDigest([]ListingEntry{{"B", ListFile}, {"a", ListFile}})
	n, _ := ListingDigest([]ListingEntry{{"B", ListFile}, {"b", ListDir}})
	if k == d || n == d || k == n {
		t.Fatal("listing digest ignores a kind or a name")
	}
}

func TestActionCloneIsDeep(t *testing.T) {
	host := "h"
	a := Action{HostImageID: &host, Recipe: []byte{1}, Inputs: []FileEntry{{Path: "a", Digest: []byte{1}}},
		Reads: []FileEntry{{Path: "b", Digest: []byte{2}}}, Consumed: []Consumed{{Target: "t", Key: []byte{3}}},
		Tools: []Tool{{Name: "n", Identity: []byte{4}}}, Env: []EnvVar{{Name: "e", Value: "v"}}}
	c := a.Clone()
	*c.HostImageID = "x"
	c.Recipe[0], c.Inputs[0].Digest[0], c.Reads[0].Digest[0] = 9, 9, 9
	c.Consumed[0].Key[0], c.Tools[0].Identity[0] = 9, 9
	c.Env[0].Value = "x"
	if host != "h" || a.Recipe[0] != 1 || a.Inputs[0].Digest[0] != 1 || a.Reads[0].Digest[0] != 2 ||
		a.Consumed[0].Key[0] != 3 || a.Tools[0].Identity[0] != 4 || a.Env[0].Value != "v" {
		t.Fatal("Clone shares memory with the original")
	}
	if z := (Action{}).Clone(); z.HostImageID != nil || z.Inputs != nil || z.Consumed != nil || z.Tools != nil {
		t.Fatal("Clone of an empty action invents sections")
	}
}

func TestListingDigestRefusals(t *testing.T) {
	for _, c := range []struct {
		name string
		es   []ListingEntry
		want string
	}{
		{"unsorted", []ListingEntry{{"b", 1}, {"a", 1}}, "not sorted"},
		{"case order", []ListingEntry{{"a", 1}, {"B", 1}}, "not sorted"},
		{"duplicate", []ListingEntry{{"a", 1}, {"a", 3}}, "duplicate"},
		{"empty name", []ListingEntry{{"", 1}}, "not a child name"},
		{"slash", []ListingEntry{{"a/b", 1}}, "not a child name"},
		{"bad utf8", []ListingEntry{{"a\xff", 1}}, "UTF-8"},
		{"kind 0", []ListingEntry{{"a", 0}}, "unknown kind"},
		{"kind 4", []ListingEntry{{"a", 4}}, "unknown kind"},
	} {
		if _, err := ListingDigest(c.es); err == nil || !strings.Contains(err.Error(), c.want) {
			t.Errorf("%s: got %v, want %q", c.name, err, c.want)
		}
	}
}

func TestTracedPackageDigest(t *testing.T) {
	own := h32(1)
	none, err := TracedPackageDigest(own, nil)
	if err != nil {
		t.Fatal(err)
	}
	pre := append([]byte("\x00\x00\x00\x00\x00\x00\x00\x0fkiln-traced-pkg\x00\x00\x00\x00\x00\x00\x00\x20"), own[:]...)
	pre = append(pre, make([]byte, 8)...)
	if none != sha256.Sum256(pre) {
		t.Fatal("T(q) with no nested packages does not match the spec's byte layout")
	}
	one, _ := TracedPackageDigest(own, []string{"a/b"})
	two, _ := TracedPackageDigest(own, []string{"a/b", "a/c"})
	other, _ := TracedPackageDigest(h32(2), nil)
	if one == none || two == one || other == none {
		t.Fatal("T(q) ignores the nested list or D(q)")
	}
	again, _ := TracedPackageDigest(own, []string{"a/b", "a/c"})
	if again != two {
		t.Fatal("T(q) is not deterministic")
	}
	for name, nested := range map[string][]string{
		"unsorted": {"b", "a"}, "duplicate": {"a", "a"}, "dotdot": {"../x"}, "empty": {""}, "slash": {"/x"},
	} {
		if _, err := TracedPackageDigest(own, nested); err == nil {
			t.Errorf("%s nested list accepted", name)
		}
	}
}

func TestCheckEntryName(t *testing.T) {
	for _, ok := range []string{"pkg:a/b", "path:x", "path:a/b.go", "list:.", "list:a/b", "pkg:code/packages/go/kiln"} {
		if err := CheckEntryName(ok); err != nil {
			t.Errorf("%q refused: %v", ok, err)
		}
	}
	for _, bad := range []string{"", "weak:", "weak:abcd", "tool:x", "policy:env.json", "glob:a", "dir:a", "a/b", "PKG:a",
		"pkg:", "path:", "list:", "path:.", "pkg:../a", "path:/abs", "path:a//b", "path:a/", "list:a/..", "path:a\xff"} {
		if err := CheckEntryName(bad); err == nil {
			t.Errorf("%q accepted", bad)
		}
	}
	long := "weak:" + strings.Repeat("x", 500)
	if err := CheckEntryName(long); err == nil || len(err.Error()) > 200 {
		t.Errorf("a long name is not clipped: %v", err)
	}
}

func TestStrongConsumed(t *testing.T) {
	w := h32(9)
	es := []EntryDigest{{"pkg:q", h32(1)}, {"list:.", h32(2)}, {"path:a", h32(3)}}
	got, err := StrongConsumed(w, es)
	if err != nil {
		t.Fatal(err)
	}
	var targets []string
	for _, c := range got {
		targets = append(targets, c.Target)
		if c.Phase != PhaseBuild || len(c.Key) != 32 {
			t.Errorf("%s: phase %q key %d bytes", c.Target, c.Phase, len(c.Key))
		}
	}
	if strings.Join(targets, ",") != "list:.,path:a,pkg:q,weak:" {
		t.Fatalf("targets %v", targets)
	}
	if hex.EncodeToString(got[3].Key) != hex.EncodeToString(w[:]) {
		t.Fatal("weak: entry does not hold the weak key")
	}
	// The result is encodable as it stands (sorted, unique, 32-byte keys).
	if _, err := ConsumedDigest(got); err != nil {
		t.Fatal(err)
	}
	// The input slice is not reordered.
	if es[0].Name != "pkg:q" {
		t.Fatal("StrongConsumed reordered its argument")
	}
	if _, err := StrongConsumed(w, []EntryDigest{{"weak:" + hex.EncodeToString(w[:]), w}}); err == nil {
		t.Fatal("a weak: manifest entry was accepted")
	}
	if _, err := StrongConsumed(w, []EntryDigest{{"path:a", w}, {"path:a", w}}); err == nil || !strings.Contains(err.Error(), "twice") {
		t.Fatalf("duplicate: %v", err)
	}
}
