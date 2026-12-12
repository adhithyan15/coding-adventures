package key

import (
	"crypto/sha256"
	"encoding/json"
	"os"
	"strings"
	"testing"
)

// A weak key and a strong key can never collide: the strong key has a weak:
// consumed entry and the weak key never does, and each key's preimage commits
// to its consumed section.
func TestWeakAndStrongNeverCollide(t *testing.T) {
	weak := weakAction()
	wa, _ := weak.ToAction()
	wk, err := Key(wa)
	if err != nil {
		t.Fatal(err)
	}
	for _, c := range wa.Consumed {
		if c.Target == WeakTarget {
			t.Fatal("a weak key carries a weak: entry")
		}
	}
	// Even a strong key over an EMPTY manifest differs from its weak key.
	cons, _ := StrongConsumed(wk, nil)
	sa := wa
	sa.Consumed = cons
	sk, err := Key(sa)
	if err != nil {
		t.Fatal(err)
	}
	if sk == wk {
		t.Fatal("strong key over an empty manifest equals the weak key")
	}
}

func TestStrongKeyMovesOnlyWithItsEntries(t *testing.T) {
	wa, _ := weakAction().ToAction()
	wk, _ := Key(wa)
	keyOf := func(es []EntryDigest) [32]byte {
		cons, err := StrongConsumed(wk, es)
		if err != nil {
			t.Fatal(err)
		}
		a := wa
		a.Consumed = cons
		k, err := Key(a)
		if err != nil {
			t.Fatal(err)
		}
		return k
	}
	base := []EntryDigest{{Name: "pkg:q", Digest: h32(1)}, {Name: "path:a", Digest: h32(2)}, {Name: "list:d", Digest: h32(3)}}
	k0 := keyOf(base)
	if keyOf([]EntryDigest{base[2], base[0], base[1]}) != k0 {
		t.Error("entry order changed the key")
	}
	for i := range base {
		moved := append([]EntryDigest(nil), base...)
		moved[i].Digest = h32(99)
		if keyOf(moved) == k0 {
			t.Errorf("changing entry %s did not change the key", base[i].Name)
		}
	}
	if keyOf(base[:2]) == k0 {
		t.Error("dropping an entry did not change the key")
	}
	// Same digest under a different entry kind is a different key.
	swapped := []EntryDigest{{Name: "pkg:a", Digest: h32(1)}, {Name: "path:q", Digest: h32(2)}, {Name: "list:d", Digest: h32(3)}}
	if keyOf(swapped) == k0 {
		t.Error("entry names do not matter")
	}
}

func TestDigestVectorErrors(t *testing.T) {
	good := sum("x")
	for name, v := range map[string]DigestVector{
		"unknown kind":     {Kind: "state-weird"},
		"bad exec":         {Kind: DigestFile, Exec: 2, ContentHex: good},
		"short content":    {Kind: DigestFile, ContentHex: "00"},
		"non-hex content":  {Kind: DigestFile, ContentHex: "zz"},
		"bad link":         {Kind: DigestLink, Target: "a\xff"},
		"stray entries 2":  {Kind: DigestNotDir, Entries: []ListingJSON{{"a", 1}}},
		"empty listing":    {Kind: DigestListing},
		"bad own":          {Kind: DigestTracedPkg, OwnDigestHex: "0"},
		"unsorted nested":  {Kind: DigestTracedPkg, OwnDigestHex: good, Nested: []string{"b", "a"}},
		"unsorted listing": {Kind: DigestListing, Entries: []ListingJSON{{"b", 1}, {"a", 1}}},
		"stray content":    {Kind: DigestAbsent, ContentHex: good},
		"stray target":     {Kind: DigestAbsent, Target: "x"},
		"stray entries":    {Kind: DigestAbsent, Entries: []ListingJSON{{"a", 1}}},
		"stray own":        {Kind: DigestAbsent, OwnDigestHex: good},
		"stray nested":     {Kind: DigestDirectory, Nested: []string{"a"}},
	} {
		if _, err := v.Compute(); err == nil {
			t.Errorf("%s: accepted", name)
		}
	}
}

func parsedVectors(t *testing.T) VectorFile {
	t.Helper()
	data, err := os.ReadFile(vectorPath)
	if err != nil {
		t.Fatal(err)
	}
	vf, err := ParseVectors(data)
	if err != nil {
		t.Fatal(err)
	}
	return vf
}

// The committed file verifies, and every traced vector kind is exercised by it.
func TestCommittedTracedVectors(t *testing.T) {
	vf := parsedVectors(t)
	if fails := vf.Verify(); len(fails) > 0 {
		t.Fatal(strings.Join(fails, "\n"))
	}
	kinds := map[string]bool{}
	for _, d := range vf.Digests {
		kinds[d.Kind] = true
	}
	for _, k := range []string{DigestAbsent, DigestDirectory, DigestFile, DigestLink, DigestMissingPkg, DigestListing, DigestNotDir, DigestTracedPkg} {
		if !kinds[k] {
			t.Errorf("no %s vector", k)
		}
	}
	// T(q) with and without nested packages must differ.
	var with, without string
	for _, d := range vf.Digests {
		switch d.Name {
		case "traced-package-nested":
			with = d.DigestHex
		case "traced-package-no-nested":
			without = d.DigestHex
		}
	}
	if with == "" || with == without {
		t.Error("T(q) vectors do not show the nested list mattering")
	}
}

// Every way a traced vector can be wrong is reported, never skipped.
func TestVerifyReportsTracedMismatches(t *testing.T) {
	mutate := map[string]func(vf *VectorFile){
		"digest":          func(vf *VectorFile) { vf.Digests[0].DigestHex = sum("wrong") },
		"digest error":    func(vf *VectorFile) { vf.Digests[0].Kind = "bogus" },
		"consumed target": func(vf *VectorFile) { vf.StrongConsumed[0].Consumed[0].Target = "pkg:other" },
		"consumed key":    func(vf *VectorFile) { vf.StrongConsumed[0].Consumed[0].KeyHex = sum("wrong") },
		"consumed count":  func(vf *VectorFile) { vf.StrongConsumed[0].Consumed = vf.StrongConsumed[0].Consumed[1:] },
		"consumed weak":   func(vf *VectorFile) { vf.StrongConsumed[0].WeakKeyHex = "00" },
		"consumed entry":  func(vf *VectorFile) { vf.StrongConsumed[0].Entries[0].DigestHex = "zz" },
		"consumed refuse": func(vf *VectorFile) { vf.StrongConsumed[0].Entries[0].Name = "weak:x" },
		"refused accepted": func(vf *VectorFile) {
			vf.RefusedEntries[0].Entries[0].Name = "pkg:fine"
		},
		"refused wrong error": func(vf *VectorFile) { vf.RefusedEntries[0].Error = "something else" },
		"refused empty error": func(vf *VectorFile) { vf.RefusedEntries[0].Error = "" },
		"refused bad weak":    func(vf *VectorFile) { vf.RefusedEntries[0].WeakKeyHex = "00" },
		"refused bad entry":   func(vf *VectorFile) { vf.RefusedEntries[0].Entries[0].DigestHex = "zz" },
		"no digests":          func(vf *VectorFile) { vf.Digests = nil },
		"no strong":           func(vf *VectorFile) { vf.StrongConsumed = nil },
		"no refused":          func(vf *VectorFile) { vf.RefusedEntries = nil },
	}
	for name, f := range mutate {
		vf := parsedVectors(t)
		// Copy the slices a mutation edits in place, so cases stay independent.
		raw, _ := json.Marshal(vf)
		_ = json.Unmarshal(raw, &vf)
		f(&vf)
		if fails := vf.Verify(); len(fails) == 0 {
			t.Errorf("%s: mutation went unnoticed", name)
		}
	}
}

func TestParseVectorsRejectsUnknownTracedField(t *testing.T) {
	data, err := os.ReadFile(vectorPath)
	if err != nil {
		t.Fatal(err)
	}
	bad := strings.Replace(string(data), `"digest_hex": "`, `"digest_hexx": "`, 1)
	if _, err := ParseVectors([]byte(bad)); err == nil {
		t.Fatal("a misspelt field in a digest vector was accepted")
	}
}

func h32(b ...byte) [32]byte { return sha256.Sum256(b) }
