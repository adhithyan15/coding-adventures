package nandcellblockpageread

import (
	"reflect"
	"testing"

	nandcellblockerase "github.com/adhithyan15/coding-adventures/code/packages/go/nand-cell-block-erase"
	nandslcstring "github.com/adhithyan15/coding-adventures/code/packages/go/nand-slc-string"
	nandwordlinebyte "github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-byte"
)

func FuzzReadCellBlockAgainstTransposeModel(f *testing.F) {
	f.Add([]byte{0, 0, 0, 0xff, 0x5a, 0xa5})
	f.Add([]byte{4, 2, 1, 0x81, 0x7e, 0x00, 0xff, 0x3c})
	f.Add([]byte{7, 3, 2, 0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80})
	f.Add([]byte{15, 8, 3, 0xff, 0x00, 0xaa, 0x55})
	f.Add([]byte{2, 1, 4, 0xfe, 0xfd, 0xfb, 0xf7})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) < 4 || len(input) > 64 {
			return
		}
		width := 1 + int(input[0]%16)
		payload := make([]byte, width)
		for index := range payload {
			payload[index] = input[(index+3)%len(input)]
		}
		fixture := makeFixture(t, payload)
		page := int64(input[1]) % int64(width)
		passChoices := []int64{0, 1799, 2500, 5000, -1, 5001}
		pass := passChoices[int(input[2])%len(passChoices)]
		switch input[2] % 8 {
		case 6:
			page = -1
		case 7:
			page = int64(width)
		}

		before, err := fixture.block.Inspect()
		if err != nil {
			t.Fatal(err)
		}
		deviceBefore, err := fixture.device.Snapshot()
		if err != nil {
			t.Fatal(err)
		}
		got, gotErr := Read(fixture.block, page, pass)
		var want nandwordlinebyte.Observation
		var wantErr error
		if page < 0 || page >= int64(width) {
			wantErr = ErrPage
		} else if pass < 0 || pass > 5000 {
			wantErr = nandslcstring.ErrPassVoltage
		} else {
			want, wantErr = modelRead(fixture.rows, page, pass)
		}
		if gotErr != wantErr {
			t.Fatalf("width=%d page=%d pass=%d error=%v want=%v", width, page, pass, gotErr, wantErr)
		}
		if wantErr != nil {
			if got != (nandwordlinebyte.Observation{}) {
				t.Fatalf("refusal returned nonzero observation: %+v", got)
			}
		} else {
			compareRead(t, got, want)
			if pass == 5000 {
				pageBytes, err := fixture.device.Read(0, int(page))
				if err != nil || len(pageBytes) != 1 || got.Byte != pageBytes[0] {
					t.Fatalf("full-pass DB01 page=%x got=0x%02x err=%v", pageBytes, got.Byte, err)
				}
			}
		}
		after, err := fixture.block.Inspect()
		if err != nil || !reflect.DeepEqual(before, after) {
			t.Fatal("Read changed its input block")
		}
		afterSnapshot, err := fixture.device.Snapshot()
		if err != nil || !reflect.DeepEqual(deviceBefore, afterSnapshot) {
			t.Fatal("Read changed the DB01 oracle")
		}
	})
}

func TestInvalidBlockAndPageResultsAreZero(t *testing.T) {
	if got, err := Read(nandcellblockerase.Block{}, -100, 6000); err != nandcellblockerase.ErrUnconfigured || got != (nandwordlinebyte.Observation{}) {
		t.Fatalf("block refusal precedence=(%+v,%v)", got, err)
	}
}
