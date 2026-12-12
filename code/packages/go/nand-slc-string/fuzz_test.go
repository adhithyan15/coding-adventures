package nandslcstring

import (
	"testing"

	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
)

// FuzzSenseAgainstSeriesModel varies widths, state assignments, heterogeneous
// thresholds, pass relationships, selection, and unconfigured members. The
// expected series result comes from integer model values rather than NMOS.
func FuzzSenseAgainstSeriesModel(f *testing.F) {
	f.Add([]byte{0, 4, 3, 2, 0, 0, 0, 0})
	f.Add([]byte{1, 7, 9, 1, 5, 0, 4, 2})
	f.Add([]byte{2, 8, 0, 2, 4, 0, 1, 3})
	f.Add([]byte{3, 2, 0, 0, 1, 0, 0, 0})
	f.Add([]byte{4, 3, 8, 0, 2, 0, 0, 0})
	f.Add([]byte{5, 3, 1, 0, 2, 0, 0, 0})
	f.Add([]byte{6, 3, 1, 0, 2, 0, 0, 0})
	f.Add([]byte{7, 3, 1, 0, 2, 0, 0, 0})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) < 8 || len(input) > 136 {
			return
		}
		mode := input[0] % 8
		width := 1 + int(input[1]%8)
		switch mode {
		case 1:
			width = 128
		case 2:
			width = 129
		case 3:
			width = 0
		}
		cells := make([]nandslccell.Cell, width)
		model := make([]modelCell, width)
		if width > 0 && width <= 128 {
			for index := 0; index < width; index++ {
				seed := input[(index+7)%len(input)]
				erased := int64(1400 + int(seed)%601)
				programmed := int64(3000 + int(seed>>1)%501)
				cell, err := nandslccell.New(cellConfig(erased, programmed))
				if err != nil {
					t.Fatalf("generated valid cell %d config: %v", index, err)
				}
				isProgrammed := seed&1 != 0
				if isProgrammed {
					cell, err = cell.Program()
					if err != nil {
						t.Fatalf("generated cell %d Program: %v", index, err)
					}
				}
				cells[index] = cell
				model[index] = modelCell{threshold: erased, programmed: isProgrammed, configured: true}
				if isProgrammed {
					model[index].threshold = programmed
				}
			}
		}

		selected := int64(input[2] % byte(max(width, 1)))
		switch mode {
		case 4:
			selected = -1
		case 5:
			selected = int64(width)
		}
		pass := int64(2500)
		if width > 0 && width <= 128 {
			reference := model[int(input[6])%width].threshold
			switch input[3] % 8 {
			case 0:
				pass = 0
			case 1:
				pass = 5000
			case 2:
				pass = reference
			case 3:
				pass = reference - 1
			case 4:
				pass = reference + 1
			case 5:
				pass = 2500
			case 6:
				pass = 2001 + int64(input[7])%999
			case 7:
				pass = int64(input[7]) * 20
			}
		}
		switch mode {
		case 6:
			pass = -1
		case 7:
			pass = 5001
		}

		// Inject an unconfigured cell independently of electrical cutoffs. The
		// model still checks it after an earlier cutoff, matching the contract.
		if width > 1 && input[5]&1 != 0 {
			index := int(input[6]) % width
			cells[index] = nandslccell.Cell{}
			model[index] = modelCell{}
		}
		before := append([]nandslccell.Cell(nil), cells...)
		want, wantErr := modelSense(model, selected, pass)
		got, gotErr := Sense(cells, selected, pass)
		if gotErr != wantErr {
			t.Fatalf("mode=%d width=%d selected=%d pass=%d error=%v model=%v", mode, width, selected, pass, gotErr, wantErr)
		}
		if gotErr == nil {
			compareObservation(t, got, want)
		} else if got != (Observation{}) {
			t.Fatalf("refusal returned partial observation: %+v", got)
		}
		for index := range cells {
			if cells[index] != before[index] {
				t.Fatalf("Sense changed input cell %d", index)
			}
		}
	})
}

func max(left, right int) int {
	if left > right {
		return left
	}
	return right
}
