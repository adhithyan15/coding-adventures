package pilot

import (
	"encoding/json"
	"io"
	"slices"
	"strings"
	"testing"
)

func TestRetiredNamesAreValidated(t *testing.T) {
	many := func(n int) string {
		names := make([]string, n)
		for i := range names {
			names[i] = strings.Repeat("x", i+1)
		}
		data, _ := json.Marshal(names)
		return string(data)
	}
	for _, good := range []string{`[]`, `["a > warrant example x"]`, many(512)} {
		if _, err := ParseRetired(json.RawMessage(good)); err != nil {
			t.Error(good[:2], err)
		}
	}
	if got, err := ParseRetired(nil); got != nil || err != nil {
		t.Error(got, err)
	}
	for _, bad := range []string{`null`, `"a"`, `{}`, `[1]`, `[null]`, `[["a"]]`, `[""]`, `["a","a"]`, `["a\nb"]`,
		`["a\u0000"]`, `["` + strings.Repeat("x", 513) + `"]`, many(513), `[`} {
		_, err := ParseRetired(json.RawMessage(bad))
		if err != errRetired {
			t.Error("read", bad, err)
		}
	}
}

type ownerText string

func (o ownerText) Open(string) (io.ReadCloser, error) {
	return io.NopCloser(strings.NewReader(string(o))), nil
}

func TestTheOwnerFileIsReadWhereTracked(t *testing.T) {
	const file = "code/kiln/owners/typescript/x.json"
	read := func(text string, tracked ...string) ([]string, error) {
		retired, _, err := ownerFile(Config{Package: "typescript/x", Texts: ownerText(text)}, tracked)
		return retired, err
	}
	got, err := read(`{"retired_tests":["a"]}`, file)
	if err != nil || !slices.Equal(got, []string{"a"}) {
		t.Fatal(got, err)
	}
	if got, err := read(`{"retired_tests":["a"]}`, "code/other"); got != nil || err != nil {
		t.Error(got, err)
	}
	if got, err := read(`{}`, file); got != nil || err != nil {
		t.Error(got, err)
	}
	for _, bad := range []string{`[`, `{"retired_tests":[1]}`, strings.Repeat(" ", maxOwnerFile+1)} {
		if _, err := read(bad, file); err == nil {
			t.Error("read", bad[:1])
		}
	}
}
