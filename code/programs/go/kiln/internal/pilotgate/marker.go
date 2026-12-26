package pilotgate

// The ownership markers (KILN22 section 8.2), one file per package:
//
//	code/kiln/owners/<language>/<name>.json
//
// One file per package means two migrations never edit the same file.  A
// package with no marker is "legacy": the older build tool alone decides it.

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"regexp"
	"sort"
	"strconv"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/pilot"
)

// The states of section 8.1, in the order a package moves through them.  A
// state's rank is what "one step per pull request" counts.
const (
	Legacy  = "legacy" // no marker
	Shadow  = "shadow"
	Native  = "native"
	Retired = "retired"
)

var rank = map[string]int{Legacy: 0, Shadow: 1, Native: 2, Retired: 3}

const (
	ownersDir    = "code/kiln/owners/"
	markerSchema = "kiln-owner/1"
	maxMarker    = 64 << 10
)

var markerPath = regexp.MustCompile(`^code/kiln/owners/([a-z0-9_-]+)/([a-z0-9_.-]+)\.json$`)

// Marker is one package's ownership record.
type Marker struct {
	Schema          string   `json:"schema"`
	Package         string   `json:"package"`
	State           string   `json:"state"`
	RequiredActions []string `json:"required_actions"`
	RemovedActions  []string `json:"removed_actions"`
	// RetiredTests, which may be left out, are declared test names that need
	// no block in the package's contract (section 5.1).
	RetiredTests []string `json:"-"`
	// Floors, which may be left out, raise the evidence floors (section 10.6).
	Floors kp.Floors `json:"-"`
}

var markerFields = []string{"schema", "package", "state", "required_actions", "removed_actions"}

// The fields a marker may leave out.
const (
	retiredField = "retired_tests"
	floorsField  = "evidence_floors"
)

// exactFields reads one JSON object and requires exactly the marker's fields,
// each spelled exactly and written once; only [retiredField] and [floorsField]
// are optional.  Go's decoder alone would accept
// "State" for "state", and let a second "state" replace the first.
func exactFields(data []byte) error {
	d := json.NewDecoder(bytes.NewReader(data))
	if t, err := d.Token(); err != nil || t != json.Delim('{') {
		return errors.New("a marker is one JSON object")
	}
	seen := map[string]bool{}
	for d.More() {
		t, err := d.Token()
		if err != nil {
			return err
		}
		key, ok := t.(string)
		if !ok || seen[key] {
			return errors.New("a field is repeated or unreadable")
		}
		seen[key] = true
		var value json.RawMessage
		if err := d.Decode(&value); err != nil {
			return err
		}
	}
	if _, err := d.Token(); err != nil {
		return err
	}
	if _, err := d.Token(); err != io.EOF {
		return errors.New("data after the JSON object")
	}
	for _, f := range markerFields {
		if !seen[f] {
			return errors.New("the field " + f + " is missing")
		}
		delete(seen, f)
	}
	delete(seen, retiredField)
	delete(seen, floorsField)
	if len(seen) > 0 {
		return errors.New("an unknown field")
	}
	return nil
}

// parseMarker reads a marker and holds it to its file name.
func parseMarker(path string, data []byte) (Marker, error) {
	var m Marker
	parts := markerPath.FindStringSubmatch(path)
	if parts == nil {
		return m, errors.New("a file under " + ownersDir + " is <language>/<name>.json")
	}
	if err := exactFields(data); err != nil {
		return m, err
	}
	if err := json.Unmarshal(data, &m); err != nil {
		return m, err
	}
	var optional struct {
		Retired json.RawMessage `json:"retired_tests"`
		Floors  json.RawMessage `json:"evidence_floors"`
	}
	if err := json.Unmarshal(data, &optional); err != nil {
		return m, err
	}
	var err error
	if m.RetiredTests, err = pilot.ParseRetired(optional.Retired); err != nil {
		return m, err
	}
	if m.Floors, err = pilot.ParseFloors(optional.Floors); err != nil {
		return m, err
	}
	switch {
	case m.Schema != markerSchema:
		return m, errors.New("the schema is " + strconv.Quote(m.Schema) + ", not " + markerSchema)
	case m.Package != parts[1]+"/"+parts[2]:
		return m, errors.New("the package is " + strconv.Quote(m.Package) + ", which is not the file's name")
	case m.State != Shadow && m.State != Native && m.State != Retired:
		return m, errors.New("the state is " + strconv.Quote(m.State) + "; a package with no marker is legacy")
	case m.RequiredActions == nil || m.RemovedActions == nil:
		return m, errors.New("the action lists are lists, not null")
	case len(m.RequiredActions) == 0:
		return m, errors.New("a marked package requires at least one action")
	}
	return m, nil
}

// markers loads every marker of a tree, keyed by package.  A file under the
// owners directory that is not a valid marker is an error: a misspelled one
// must not be silently ignored.
func markers(tree Tree, tracked []string) (map[string]Marker, error) {
	out := map[string]Marker{}
	for _, f := range tracked {
		if !strings.HasPrefix(f, ownersDir) {
			continue
		}
		data, err := read(tree, f, maxMarker)
		if err != nil {
			return nil, err
		}
		m, err := parseMarker(f, data)
		if err != nil {
			return nil, errors.New(f + ": " + err.Error())
		}
		out[m.Package] = m
	}
	return out, nil
}

func union(a, b []string) []string {
	seen := map[string]bool{}
	var out []string
	for _, list := range [][]string{a, b} {
		for _, v := range list {
			if !seen[v] {
				seen[v] = true
				out = append(out, v)
			}
		}
	}
	sort.Strings(out)
	return out
}

func contains(list []string, want string) bool {
	for _, v := range list {
		if v == want {
			return true
		}
	}
	return false
}
