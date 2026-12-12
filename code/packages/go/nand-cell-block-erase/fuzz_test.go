package nandcellblockerase

import (
	"reflect"
	"testing"

	nandflash "github.com/adhithyan15/coding-adventures/code/packages/go/nand-flash"
	nandwordlineprogram "github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-program"
)

// FuzzEraseBlockAgainstDB01 compares byte pages, one-shot markers, and bounded
// wear across short generated histories. A separate ceiling seed tests the
// portable maximum without iterating millions of prior device erases.
func FuzzEraseBlockAgainstDB01(f *testing.F) {
	f.Add([]byte{0, 2, 1, 0x00, 0xff, 0x5a, 0xa5, 0x01, 0xfe, 0x80})
	f.Add([]byte{1, 0, 0, 0xff, 0xff, 0xff, 0xff})
	f.Add([]byte{2, 1, 1, 0x00, 0x7e, 0x81, 0x55})
	f.Add([]byte{3, 2, 0, 0xff, 0x00, 0xff, 0x00})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) < 4 || len(input) > 64 {
			return
		}
		lineCount := 1 + int(input[0]%8)
		var maximum uint64
		switch input[1] % 4 {
		case 0:
			maximum = 0
		case 1:
			maximum = 1
		case 2:
			maximum = 3
		case 3:
			maximum = safeMaximum
		}
		completed := uint64(0)
		if maximum == safeMaximum {
			completed = maximum - 1
		} else if maximum > 0 {
			completed = uint64(input[2]) % (maximum + 1)
		}

		payloads := make([]byte, lineCount)
		lines := make([]nandwordlineprogram.WordLine, lineCount)
		for index := range payloads {
			payloads[index] = input[(index+3)%len(input)]
			line := erasedWordLine(t, index+int(input[0]))
			var err error
			lines[index], err = line.Program(payloads[index])
			if err != nil {
				t.Fatalf("line %d program: %v", index, err)
			}
		}
		block, err := New(lines, completed, maximum)
		if err != nil {
			t.Fatalf("block admission: %v", err)
		}
		before := block
		if maximum == safeMaximum {
			next, err := block.Erase()
			if err != nil {
				t.Fatalf("portable ceiling final erase: %v", err)
			}
			observation, err := next.Inspect()
			if err != nil || observation.CompletedErases != safeMaximum {
				t.Fatalf("portable ceiling result=(%#v,%v)", observation, err)
			}
			if refused, err := next.Erase(); err != ErrEraseLimit || !reflect.DeepEqual(refused, next) {
				t.Fatalf("portable ceiling refusal=(%#v,%v)", refused, err)
			}
			return
		}

		device, err := nandflash.New(nandflash.Config{
			Geometry:       nandflash.Geometry{Blocks: 1, PagesPerBlock: lineCount, PageSizeBytes: 1},
			MaxEraseCycles: &maximum,
		})
		if err != nil {
			t.Fatalf("DB01 new: %v", err)
		}
		for cycle := uint64(0); cycle < completed; cycle++ {
			if err := device.EraseBlock(0); err != nil {
				t.Fatalf("DB01 prior erase: %v", err)
			}
		}
		for index, payload := range payloads {
			if err := device.Program(0, index, []byte{payload}); err != nil {
				t.Fatalf("DB01 program %d: %v", index, err)
			}
		}
		requireSameDB01State(t, block, device)
		if completed == maximum {
			next, err := block.Erase()
			if err != ErrEraseLimit || !reflect.DeepEqual(next, before) {
				t.Fatalf("exhausted result=(%#v,%v)", next, err)
			}
			requireSameDB01State(t, next, device)
			return
		}
		next, err := block.Erase()
		if err != nil {
			t.Fatalf("erase block: %v", err)
		}
		if err := device.EraseBlock(0); err != nil {
			t.Fatalf("DB01 erase: %v", err)
		}
		requireSameDB01State(t, next, device)
	})
}
