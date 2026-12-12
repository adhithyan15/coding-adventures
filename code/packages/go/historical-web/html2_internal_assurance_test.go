package historicalweb

import (
	"math"
	"testing"
)

func TestSimpleHTML2TagAtRejectsInvalidIndexes(t *testing.T) {
	source := "<P>x</P>"
	indexes := []struct {
		name  string
		index int
	}{
		{name: "negative", index: -1},
		{name: "at-end", index: len(source)},
		{name: "past-end", index: len(source) + 1},
		{name: "maximum-int", index: math.MaxInt},
		{name: "non-opening-byte", index: 1},
		{name: "empty-source-end", index: 0},
	}
	for _, test := range indexes {
		t.Run(test.name, func(t *testing.T) {
			input := source
			if test.name == "empty-source-end" {
				input = ""
			}
			event, end, ok := simpleHTML2TagAt(input, test.index)
			if ok {
				t.Fatalf("accepted invalid start index %d", test.index)
			}
			if end != test.index {
				t.Fatalf("invalid start returned end %d, want original index %d", end, test.index)
			}
			if event != 0 {
				t.Fatalf("invalid start returned event %d", event)
			}
		})
	}
}
