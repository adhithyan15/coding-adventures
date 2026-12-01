package historicalweb

import (
	"math"
	"testing"
)

func TestHTML2ListsTagAtRejectsInvalidIndexesWithoutSlicing(t *testing.T) {
	source := "<UL><LI>x</LI></UL>"
	indexes := []struct {
		name  string
		input string
		index int
	}{
		{name: "negative", input: source, index: -1},
		{name: "at-end", input: source, index: len(source)},
		{name: "past-end", input: source, index: len(source) + 1},
		{name: "maximum-int", input: source, index: math.MaxInt},
		{name: "non-opening-byte", input: source, index: 1},
		{name: "empty-source", input: "", index: 0},
	}
	for _, test := range indexes {
		t.Run(test.name, func(t *testing.T) {
			event, end, ok := html2ListsTagAt(test.input, test.index)
			if ok || event != 0 || end != test.index {
				t.Fatalf("invalid index returned (%d,%d,%t), want (0,%d,false)", event, end, ok, test.index)
			}
		})
	}
}
