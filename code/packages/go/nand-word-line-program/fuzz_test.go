package nandwordlineprogram

import (
	"testing"

	nandslccell "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-cell"
)

// FuzzProgramWordLineAgainstByteModel varies eight cell configurations,
// initial-charge admission, and ordered payloads while comparing every result
// with a separate bit-indexed model.
func FuzzProgramWordLineAgainstByteModel(f *testing.F) {
	f.Add([]byte{0, 7, 3, 19, 27, 37, 43, 51, 61, 71}, byte(0xa5), byte(0x5a))
	f.Add([]byte{1, 7, 3, 19, 27, 37, 43, 51, 61, 71}, byte(0x00), byte(0xff))
	f.Add([]byte{2, 7, 3, 19, 27, 37, 43, 51, 61, 71}, byte(0xff), byte(0x00))
	f.Add([]byte{3, 7, 3, 19, 27, 37, 43, 51, 61, 71}, byte(0xff), byte(0xff))
	f.Add([]byte{4, 7, 3, 19, 27, 37, 43, 51, 61, 71}, byte(0x00), byte(0x00))
	f.Add([]byte{5, 7, 3, 19, 27, 37, 43, 51, 61, 71}, byte(0x3c), byte(0xc3))
	f.Fuzz(func(t *testing.T, input []byte, first, second byte) {
		if len(input) < 10 || len(input) > 128 {
			return
		}
		mode := input[0] % 6
		var cells [bitLines]nandslccell.Cell
		var model [bitLines]modelCell
		for index := 0; index < bitLines; index++ {
			seed := input[(index+1)%len(input)]
			erased := int64(1400 + int(seed)%601)
			programmed := int64(3000 + int(seed>>1)%501)
			config := nandslccell.Config{
				ErasedBand:                   nandslccell.ThresholdBand{MinMilliVolts: 1000, MaxMilliVolts: 2000},
				ProgrammedBand:               nandslccell.ThresholdBand{MinMilliVolts: 3000, MaxMilliVolts: 3500},
				ErasedThresholdMilliVolts:    erased,
				ProgramChargeShiftMilliVolts: programmed - erased,
				ReadGateMilliVolts:           2500,
			}
			cell, err := nandslccell.New(config)
			if err != nil {
				t.Fatalf("generated cell %d config: %v", index, err)
			}
			cells[index] = cell
			model[index] = modelCell{
				erasedThreshold: erased, programmedThreshold: programmed, configured: true,
			}
		}

		firstProgrammed := int(input[1]) % bitLines
		firstUnconfigured := int(input[2]) % bitLines
		switch mode {
		case 1:
			programmed, err := cells[firstProgrammed].Program()
			if err != nil {
				t.Fatal(err)
			}
			cells[firstProgrammed] = programmed
			model[firstProgrammed].initiallyProgrammed = true
		case 2:
			cells[firstUnconfigured] = nandslccell.Cell{}
			model[firstUnconfigured].configured = false
		case 3:
			cells[firstUnconfigured] = nandslccell.Cell{}
			model[firstUnconfigured].configured = false
			programmedIndex := (firstUnconfigured + 1) % bitLines
			programmed, err := cells[programmedIndex].Program()
			if err != nil {
				t.Fatal(err)
			}
			cells[programmedIndex] = programmed
			model[programmedIndex].initiallyProgrammed = true
		case 4:
			programmed, err := cells[firstProgrammed].Program()
			if err != nil {
				t.Fatal(err)
			}
			cells[firstProgrammed] = programmed
			model[firstProgrammed].initiallyProgrammed = true
			unconfiguredIndex := (firstProgrammed + 1) % bitLines
			cells[unconfiguredIndex] = nandslccell.Cell{}
			model[unconfiguredIndex].configured = false
		}

		wantErr := modelInitialError(model)
		line, err := New(cells)
		if err != wantErr {
			t.Fatalf("New mode=%d error=%v, model=%v", mode, err, wantErr)
		}
		before := cells
		if wantErr != nil {
			if line != (WordLine{}) {
				t.Fatalf("refused initial cells returned %#v", line)
			}
			return
		}
		if cells != before {
			t.Fatal("New changed its input cells")
		}

		afterFirst, err := line.Program(first)
		if err != nil {
			t.Fatalf("first payload 0x%02x: %v", first, err)
		}
		observation, err := afterFirst.Inspect()
		if err != nil {
			t.Fatal(err)
		}
		wantModel := model
		for index := 0; index < bitLines; index++ {
			wantModel[index].programmed = first&(byte(1)<<uint(index)) == 0
		}
		checkAgainstModel(t, observation, wantModel, first, true)
		if cells != before {
			t.Fatal("Program changed the source cell array")
		}
		if got, err := afterFirst.Program(second); err != ErrProgrammed || got != afterFirst {
			t.Fatalf("second payload 0x%02x returned (%#v,%v), want unchanged and ErrProgrammed", second, got, err)
		}
	})
}

func modelInitialError(cells [bitLines]modelCell) error {
	for _, cell := range cells {
		if !cell.configured {
			return nandslccell.ErrUnconfigured
		}
		if cell.initiallyProgrammed {
			return ErrInitialCharge
		}
	}
	return nil
}
