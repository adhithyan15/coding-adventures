package nandcellblockhistory

import "testing"

func FuzzModeledNANDBlockHistories(f *testing.F) {
	f.Add([]byte{0, 2, 4, 1, 1, 0xff, 0, 0, 0, 2, 1, 0})
	f.Add([]byte{4, 1, 5, 1, 0, 0x00, 0, 1, 0, 2, 0, 0})
	f.Add([]byte{7, 3, 6, 1, 1, 0x5a, 0, 0, 0, 2, 0, 0})
	f.Add([]byte{1, 0, 3, 0, 0, 0xff, 0, 0, 0})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) < 3 || len(input) > 64 {
			return
		}
		width := 1 + int(input[0]%8)
		maximum := uint64(input[1] % 4)
		operationCount := int(input[2] % 9)
		history := make([]operation, 0, operationCount)
		for index, offset := 0, 3; index < operationCount && offset+2 < len(input); index, offset = index+1, offset+3 {
			kind := operationKind(input[offset] % 3)
			selector := int(input[offset+1]) % (width + 2)
			page := int64(selector - 1)
			history = append(history, operation{kind: kind, page: page, payload: input[offset+2]})
		}
		applyHistory(t, width, maximum, history)
	})
}
