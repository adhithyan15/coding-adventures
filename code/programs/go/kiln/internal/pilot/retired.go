package pilot

// Retired test names (KILN22 section 5.1, D-KILN22-retired).
//
// A package's owner file may list declared test names that no longer stand for
// a block of its contract, so that the block can be removed in one change and
// the test in the next.  The file is read from the tree under test, by a run in
// the gate and a run by hand alike.

import (
	"encoding/json"
	"errors"
	"slices"
)

const (
	ownersRoot    = "code/kiln/owners"
	maxOwnerFile  = 64 << 10
	maxRetired    = 512
	maxTestLength = 512
)

var errRetired = errors.New("retired_tests is not a list of distinct test names")

// ParseRetired reads the value of an owner file's "retired_tests": absent, or
// a list of at most 512 distinct names, each as a declaration spells a test.
// The error is fixed text.
func ParseRetired(value json.RawMessage) ([]string, error) {
	if value == nil {
		return nil, nil
	}
	var decoded any
	if err := json.Unmarshal(value, &decoded); err != nil {
		return nil, errRetired
	}
	list, ok := decoded.([]any)
	if !ok || len(list) > maxRetired {
		return nil, errRetired
	}
	names, err := stringList(list, maxTestLength, true)
	if err != nil {
		return nil, errRetired
	}
	return names, nil
}

// retiredTests reads the package's owner file, if the tree tracks one.
func retiredTests(c Config, tracked []string) ([]string, error) {
	file := ownersRoot + "/" + c.Package + ".json"
	if !slices.Contains(tracked, file) {
		return nil, nil
	}
	data, err := readUpTo(c.Texts, file, maxOwnerFile)
	if err != nil {
		return nil, err
	}
	var owner struct {
		Retired json.RawMessage `json:"retired_tests"`
	}
	if err := json.Unmarshal(data, &owner); err != nil {
		return nil, errors.New("the owner file is not a JSON object")
	}
	return ParseRetired(owner.Retired)
}
