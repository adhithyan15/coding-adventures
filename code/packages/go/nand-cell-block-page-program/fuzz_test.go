package nandcellblockpageprogram

import (
	"reflect"
	"testing"

	nandwordlineprogram "github.com/adhithyan15/coding-adventures/code/packages/go/nand-word-line-program"
)

func FuzzProgramBlockPageAgainstDB01(f *testing.F) {
	f.Add([]byte{0, 0, 0, 0, 0, 0xff, 0x5a, 0xa5})
	f.Add([]byte{4, 2, 3, 2, 1, 0x81, 0x7e, 0x00, 0xff, 0x3c})
	f.Add([]byte{7, 6, 0, 0, 0x80, 0x00, 0xff, 0xaa, 0x55, 0x0f})
	f.Add([]byte{2, 1, 1, 1, 2, 0xff, 0xff, 0xff})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) < 6 || len(input) > 64 {
			return
		}
		width := 1 + int(input[0]%8)
		maximum := uint64(input[2] % 4)
		completed := uint64(input[3]) % (maximum + 1)
		payloads := make([]byte, width)
		marked := make([]bool, width)
		for page := range payloads {
			payloads[page] = input[(page+5)%len(input)]
			marked[page] = input[(page+4)%len(input)]&1 != 0
		}
		fixture := buildFixture(t, payloads, marked, completed, maximum)
		page := int64(input[1]) % int64(width)
		if input[4]%8 == 6 {
			page = -1
		} else if input[4]%8 == 7 {
			page = int64(width)
		}
		payload := input[5]
		before, err := fixture.block.Inspect()
		if err != nil {
			t.Fatal(err)
		}
		deviceBefore, err := fixture.device.Snapshot()
		if err != nil {
			t.Fatal(err)
		}
		got, gotErr := Program(fixture.block, page, payload)
		var wantErr error
		if page < 0 || page >= int64(width) {
			wantErr = ErrPage
		} else if marked[page] {
			wantErr = nandwordlineprogram.ErrProgrammed
		} else {
			if err := fixture.device.Program(0, int(page), []byte{payload}); err != nil {
				t.Fatalf("DB01 program page=%d: %v", page, err)
			}
		}
		if gotErr != wantErr {
			t.Fatalf("width=%d page=%d payload=0x%02x err=%v want=%v", width, page, payload, gotErr, wantErr)
		}
		if wantErr != nil {
			if !reflect.DeepEqual(got, fixture.block) {
				t.Fatal("refused write changed block")
			}
			deviceAfter, err := fixture.device.Snapshot()
			if err != nil || !reflect.DeepEqual(deviceBefore, deviceAfter) {
				t.Fatal("refused write changed DB01")
			}
		} else {
			compareBlockWithDB01(t, got, fixture.device)
			oldAgain, err := fixture.block.Inspect()
			if err != nil || !reflect.DeepEqual(before, oldAgain) {
				t.Fatal("successful write changed input block")
			}
		}
	})
}
