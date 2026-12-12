package nandwordlinebyte

import (
	"testing"

	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
)

// FuzzWordLineAgainstMatrixModel varies width shape, selected ordinal, pass
// voltage, cell assignments, and unconfigured entries. The oracle packs
// integer-model string results without calling production Sense methods.
func FuzzWordLineAgainstMatrixModel(f *testing.F) {
	f.Add([]byte{0, 3, 1, 7, 2, 0, 0, 0})
	f.Add([]byte{1, 9, 4, 1, 7, 0, 3, 2})
	f.Add([]byte{2, 3, 0, 0, 1, 0, 0, 0})
	f.Add([]byte{3, 1, 0, 7, 0, 0, 0, 0})
	f.Add([]byte{4, 3, 1, 0, 2, 0, 0, 0})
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

		var strings [BitLines][]nandslccell.Cell
		var model [BitLines][]cellModel
		for bitLine := 0; bitLine < BitLines; bitLine++ {
			strings[bitLine] = make([]nandslccell.Cell, width)
			model[bitLine] = make([]cellModel, width)
		}
		if width > 0 && width <= 128 {
			for bitLine := 0; bitLine < BitLines; bitLine++ {
				for position := 0; position < width; position++ {
					seed := input[(bitLine*17+position*7+8)%len(input)]
					erased := int64(1400 + int(seed)%601)
					programmed := int64(3000 + int(seed>>1)%501)
					isProgrammed := seed&1 != 0
					cell, err := nandslccell.New(cellConfig(erased, programmed))
					if err != nil {
						t.Fatalf("generated cell (%d,%d) config: %v", bitLine, position, err)
					}
					if isProgrammed {
						cell, err = cell.Program()
						if err != nil {
							t.Fatalf("generated cell (%d,%d) Program: %v", bitLine, position, err)
						}
					}
					strings[bitLine][position] = cell
					threshold := erased
					if isProgrammed {
						threshold = programmed
					}
					model[bitLine][position] = cellModel{
						threshold:  threshold,
						programmed: isProgrammed,
						configured: true,
					}
				}
			}
		}

		wordLine := int64(0)
		if width > 0 {
			wordLine = int64(input[2]) % int64(width)
		}
		if mode == 4 {
			wordLine = -1
		} else if mode == 5 {
			wordLine = int64(width)
		}

		pass := int64(2500)
		if width > 0 && width <= 128 {
			probeLine := int(input[6]) % BitLines
			probePosition := int(input[4]) % width
			if width > 1 && int64(probePosition) == wordLine {
				probePosition = (probePosition + 1) % width
			}
			probeThreshold := model[probeLine][probePosition].threshold
			switch input[3] % 8 {
			case 0:
				pass = 0
			case 1:
				pass = 5000
			case 2:
				pass = probeThreshold
			case 3:
				pass = probeThreshold - 1
			case 4:
				pass = probeThreshold + 1
			case 5:
				pass = 2500
			case 6:
				pass = 2001 + int64(input[7])%999
			case 7:
				pass = int64(input[7]) * 20
			}
		}
		if mode == 6 {
			pass = -1
		} else if mode == 7 {
			pass = 5001
		}

		// A zero cell may appear after a pass cutoff. The model still checks every
		// string and must preserve the lower cell refusal with a zero byte result.
		if width > 1 && width <= 128 && input[5]&0x80 != 0 {
			bitLine := int(input[6]) % BitLines
			position := int(input[7]) % width
			strings[bitLine][position] = nandslccell.Cell{}
			model[bitLine][position] = cellModel{}
		}

		before := cloneStrings(strings)
		want, wantErr := modelWordLine(model, wordLine, pass)
		got, gotErr := Sense(strings, wordLine, pass)
		if gotErr != wantErr {
			t.Fatalf("mode=%d width=%d wordLine=%d pass=%d error=%v model=%v", mode, width, wordLine, pass, gotErr, wantErr)
		}
		if gotErr == nil {
			compareObservation(t, got, want)
		} else if got != (Observation{}) {
			t.Fatalf("refusal returned partial observation: %+v", got)
		}
		compareStrings(t, strings, before)
	})
}
