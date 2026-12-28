package pilotgate

// The two trees the gate reads, and the mixture of them that the actions run
// on.

import (
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"io"
	"sort"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
)

// Tree is one checkout: its tracked files, and their bytes.  Open also serves
// a file a command made since, so that its digest can be read.
type Tree interface {
	pilot.HostEntryList
	pilot.HostTextRead
}

const maxFile = 16 << 20

func read(t Tree, name string, limit int) ([]byte, error) {
	r, err := t.Open(name)
	if err != nil {
		return nil, err
	}
	defer r.Close()
	data, err := io.ReadAll(io.LimitReader(r, int64(limit)+1))
	if err == nil && len(data) > limit {
		err = errors.New(name + " is larger than the gate reads")
	}
	return data, err
}

// digestOf is the SHA-256 of a file, or "" if it cannot be read.
func digestOf(t Tree, name string) string {
	data, err := read(t, name, maxFile)
	if err != nil {
		return ""
	}
	h := sha256.Sum256(data)
	return hex.EncodeToString(h[:])
}

// Overlay is the head tree with every path under one of the prefixes taken
// from base instead: the test tooling that judges the package (section 5.1).
//
//	path                                    served from
//	code/packages/<lang>/<pilot>/...        head
//	code/packages/<lang>/<test library>/... base
//
// The base tree's listing decides which files exist under a prefix, so a file
// the head adds there is not seen, and one it deletes is still there.
type Overlay struct {
	Head, Base Tree
	Prefixes   []string
}

func (o Overlay) fromBase(name string) bool {
	for _, p := range o.Prefixes {
		if strings.HasPrefix(name, p) {
			return true
		}
	}
	return false
}

// Files lists the mixture, sorted.
func (o Overlay) Files(root string, patterns []string) ([]string, error) {
	head, err := o.Head.Files(root, patterns)
	if err != nil {
		return nil, err
	}
	base, err := o.Base.Files(root, patterns)
	if err != nil {
		return nil, err
	}
	var out []string
	for _, f := range head {
		if !o.fromBase(f) {
			out = append(out, f)
		}
	}
	for _, f := range base {
		if o.fromBase(f) {
			out = append(out, f)
		}
	}
	sort.Strings(out)
	return out, nil
}

// Open reads from whichever tree owns the path.
func (o Overlay) Open(name string) (io.ReadCloser, error) {
	if o.fromBase(name) {
		return o.Base.Open(name)
	}
	return o.Head.Open(name)
}
