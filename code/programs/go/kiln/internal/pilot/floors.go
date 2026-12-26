package pilot

// Raised evidence floors (KILN22 section 10.6).
//
// The judge holds floors of its own.  A package's owner file may raise one; the
// gate refuses a change that lowers it again.  A value below the judge's own
// has no effect, because the judge takes the higher of the two.

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

const maxFloor = 1_000_000_000

var errFloors = errors.New("evidence_floors is not an object of cases, iterations and accepted, each a whole number from 1 to 1000000000")

// ParseFloors reads the value of an owner file's "evidence_floors": absent, or
// an object with any of the three counts, each spelled exactly and written
// once.  The error is fixed text.
func ParseFloors(value json.RawMessage) (kp.Floors, error) {
	var floors, none kp.Floors
	if value == nil {
		return none, nil
	}
	d := json.NewDecoder(bytes.NewReader(value))
	if t, err := d.Token(); err != nil || t != json.Delim('{') {
		return none, errFloors
	}
	fields := map[string]*int{"cases": &floors.Cases, "iterations": &floors.Iterations, "accepted": &floors.Accepted}
	for d.More() {
		t, err := d.Token()
		if err != nil {
			return none, errFloors
		}
		key, _ := t.(string)
		field := fields[key]
		// A count already set was written twice.
		if field == nil || *field != 0 {
			return none, errFloors
		}
		if err := d.Decode(field); err != nil || *field < 1 || *field > maxFloor {
			return none, errFloors
		}
	}
	if _, err := d.Token(); err != nil {
		return none, errFloors
	}
	if _, err := d.Token(); err != io.EOF {
		return none, errFloors
	}
	return floors, nil
}
