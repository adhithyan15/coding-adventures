package pilot

import (
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

func TestFloorsAreRead(t *testing.T) {
	for text, want := range map[string]kp.Floors{
		`{}`:             {},
		`{"cases":2000}`: {Cases: 2000},
		`{"accepted":3,"iterations":1,"cases":1000000000}`: {Cases: maxFloor, Iterations: 1, Accepted: 3},
	} {
		if got, err := ParseFloors([]byte(text)); err != nil || got != want {
			t.Error(text, got, err)
		}
	}
	if got, err := ParseFloors(nil); err != nil || got != (kp.Floors{}) {
		t.Error(got, err)
	}
}

// Anything else is refused, so that a floor is never silently dropped.
func TestCWE20_BadFloorsAreRefused(t *testing.T) {
	for _, bad := range []string{``, `null`, `[]`, `3`, `{"Cases":1}`, `{"other":1}`, `{"cases":0}`,
		`{"cases":-1}`, `{"cases":1.5}`, `{"cases":"1"}`, `{"cases":null}`, `{"cases":1000000001}`,
		`{"cases":5,"cases":1}`, `{"cases":1}{}`, `{"cases":1`, `{"cases":`, `{"cases":1,}`} {
		if got, err := ParseFloors([]byte(bad)); err == nil {
			t.Error("read", bad, got)
		}
	}
}

func TestTheOwnerFilesFloorsReachTheRun(t *testing.T) {
	const file = "code/kiln/owners/typescript/x.json"
	read := func(text string) (kp.Floors, error) {
		_, floors, err := ownerFile(Config{Package: "typescript/x", Texts: ownerText(text)}, []string{file})
		return floors, err
	}
	if floors, err := read(`{"evidence_floors":{"iterations":30000}}`); err != nil || floors.Iterations != 30000 {
		t.Error(floors, err)
	}
	if _, err := read(`{"evidence_floors":7}`); err == nil || !strings.Contains(err.Error(), "evidence_floors") {
		t.Error(err)
	}
}
