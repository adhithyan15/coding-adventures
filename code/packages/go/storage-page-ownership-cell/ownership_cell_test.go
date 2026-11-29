package storagepageownershipcell

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"hash/crc32"
	"testing"

	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
)

const testMaxPageID int64 = 9_007_199_254_740_990
const modelMaxScalar uint64 = 9_007_199_254_740_991

func modelValidState(state storagepagelifecycle.State) bool {
	switch uint8(state.Phase) {
	case 0:
		return state == (storagepagelifecycle.State{})
	case 1, 2, 4:
		return state.Generation > 0 && state.Generation <= modelMaxScalar && state.Epoch == 0 && state.CommitLSN == 0
	case 3:
		return state.Generation > 0 && state.Generation <= modelMaxScalar &&
			state.Epoch > 0 && state.Epoch <= modelMaxScalar && state.CommitLSN > 0 && state.CommitLSN <= modelMaxScalar
	default:
		return false
	}
}

func modelError(got, want error) bool { return got == want }

func modelEncode(width, pageID int64, state storagepagelifecycle.State) ([]byte, error) {
	if width < 56 || width > 65_536 {
		return nil, ErrWidth
	}
	if pageID < 0 || uint64(pageID) > uint64(testMaxPageID) {
		return nil, ErrPageID
	}
	if !modelValidState(state) {
		return nil, storagepagelifecycle.ErrState
	}
	page := make([]byte, int(width))
	if state == (storagepagelifecycle.State{}) {
		return page, nil
	}
	payload := make([]byte, 40)
	copy(payload[:4], []byte{'D', 'B', 'O', 'L'})
	payload[4], payload[5] = 1, byte(state.Phase)
	fields := []uint64{uint64(pageID) + 1, state.Generation, state.Epoch, state.CommitLSN}
	for index, value := range fields {
		binary.LittleEndian.PutUint64(payload[8+index*8:16+index*8], value)
	}
	frame := modelFrame(payload)
	copy(page[:len(frame)], frame)
	return page, nil
}

func modelDecode(page []byte, pageID int64) (storagepagelifecycle.State, error) {
	if len(page) < 56 || len(page) > 65_536 {
		return storagepagelifecycle.State{}, ErrWidth
	}
	if pageID < 0 || uint64(pageID) > uint64(testMaxPageID) {
		return storagepagelifecycle.State{}, ErrPageID
	}
	zero := true
	for _, value := range page {
		if value != 0 {
			zero = false
			break
		}
	}
	if zero {
		return storagepagelifecycle.State{}, nil
	}
	frame := page[:56]
	if string(frame[:4]) != "DBRF" {
		return storagepagelifecycle.State{}, storagerecordframe.ErrMagic
	}
	if frame[4] != 1 {
		return storagepagelifecycle.State{}, storagerecordframe.ErrVersion
	}
	if frame[5] != 0 || frame[6] != 0 || frame[7] != 0 {
		return storagepagelifecycle.State{}, storagerecordframe.ErrReserved
	}
	if binary.LittleEndian.Uint32(frame[8:12]) != 40 {
		return storagepagelifecycle.State{}, storagerecordframe.ErrPayloadLength
	}
	if crc32.Checksum(frame[:52], crc32.MakeTable(crc32.Castagnoli)) != binary.LittleEndian.Uint32(frame[52:56]) {
		return storagepagelifecycle.State{}, storagerecordframe.ErrChecksum
	}
	payload := frame[12:52]
	if string(payload[:4]) != "DBOL" || payload[4] != 1 || payload[5] == 0 || payload[6] != 0 || payload[7] != 0 {
		return storagepagelifecycle.State{}, ErrCellHeader
	}
	if binary.LittleEndian.Uint64(payload[8:16]) != uint64(pageID)+1 {
		return storagepagelifecycle.State{}, ErrCellPageID
	}
	state := storagepagelifecycle.State{
		Phase:      storagepagelifecycle.Phase(payload[5]),
		Generation: binary.LittleEndian.Uint64(payload[16:24]),
		Epoch:      binary.LittleEndian.Uint64(payload[24:32]),
		CommitLSN:  binary.LittleEndian.Uint64(payload[32:40]),
	}
	if !modelValidState(state) {
		return storagepagelifecycle.State{}, storagepagelifecycle.ErrState
	}
	for _, value := range page[56:] {
		if value != 0 {
			return storagepagelifecycle.State{}, ErrPadding
		}
	}
	return state, nil
}

func modelFrame(payload []byte) []byte {
	frame := make([]byte, 56)
	copy(frame[:4], []byte{'D', 'B', 'R', 'F'})
	frame[4] = 1
	binary.LittleEndian.PutUint32(frame[8:12], 40)
	copy(frame[12:52], payload)
	binary.LittleEndian.PutUint32(frame[52:56], crc32.Checksum(frame[:52], crc32.MakeTable(crc32.Castagnoli)))
	return frame
}

func payloadFor(pageID int64, state storagepagelifecycle.State) []byte {
	payload := make([]byte, 40)
	copy(payload[:4], "DBOL")
	payload[4], payload[5] = 1, byte(state.Phase)
	for index, value := range []uint64{uint64(pageID) + 1, state.Generation, state.Epoch, state.CommitLSN} {
		binary.LittleEndian.PutUint64(payload[8+index*8:16+index*8], value)
	}
	return payload
}

func wrapPayload(width int, payload []byte) []byte {
	page := make([]byte, width)
	copy(page, modelFrame(payload))
	return page
}

func TestIndependentGoldenAndAllLifecyclePhases(t *testing.T) {
	goldenState := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 7, Epoch: 11, CommitLSN: 13}
	got, err := EncodePage(56, 0, goldenState)
	if err != nil {
		t.Fatal(err)
	}
	const goldenHex = "44425246010000002800000044424f4c01030000010000000000000007000000000000000b000000000000000d00000000000000e152a6bf"
	if hex.EncodeToString(got) != goldenHex {
		t.Fatalf("golden bytes=%x", got)
	}
	for _, state := range []storagepagelifecycle.State{
		{},
		{Phase: storagepagelifecycle.Reserved, Generation: 1},
		{Phase: storagepagelifecycle.Live, Generation: modelMaxScalar},
		{Phase: storagepagelifecycle.Retired, Generation: modelMaxScalar, Epoch: modelMaxScalar, CommitLSN: modelMaxScalar},
		{Phase: storagepagelifecycle.Reusable, Generation: 3},
	} {
		for _, width := range []int64{56, 64, 65_536} {
			for _, pageID := range []int64{0, 17, testMaxPageID} {
				want, wantErr := modelEncode(width, pageID, state)
				encoded, err := EncodePage(width, pageID, state)
				if err != wantErr || !bytes.Equal(encoded, want) {
					t.Fatalf("EncodePage(%d,%d,%+v)=(%x,%v), want=(%x,%v)", width, pageID, state, encoded, err, want, wantErr)
				}
				decoded, err := DecodePage(encoded, pageID)
				if err != nil || decoded != state {
					t.Fatalf("round-trip (%d,%d,%+v)=(%+v,%v)", width, pageID, state, decoded, err)
				}
			}
		}
	}
	first, _ := EncodePage(64, 3, goldenState)
	second, _ := EncodePage(64, 3, goldenState)
	first[56] = 0xff
	if second[56] != 0 || !bytes.Equal(second, mustModelEncode(t, 64, 3, goldenState)) {
		t.Fatal("EncodePage returned aliased page storage")
	}
}

func mustModelEncode(t *testing.T, width, pageID int64, state storagepagelifecycle.State) []byte {
	t.Helper()
	page, err := modelEncode(width, pageID, state)
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func TestWidthThenIdentityThenStatePrecedence(t *testing.T) {
	invalidState := storagepagelifecycle.State{Phase: storagepagelifecycle.Reserved}
	for _, width := range []int64{55, 65_537, -1} {
		if got, err := EncodePage(width, -1, invalidState); got != nil || err != ErrWidth {
			t.Fatalf("Encode width precedence=(%v,%v)", got, err)
		}
		if got, err := DecodePage(make([]byte, max(0, int(width))), -1); got != (storagepagelifecycle.State{}) || err != ErrWidth {
			t.Fatalf("Decode width precedence=(%+v,%v)", got, err)
		}
	}
	for _, pageID := range []int64{-1, testMaxPageID + 1} {
		if got, err := EncodePage(56, pageID, invalidState); got != nil || err != ErrPageID {
			t.Fatalf("Encode ID precedence=(%v,%v)", got, err)
		}
		if got, err := DecodePage(make([]byte, 56), pageID); got != (storagepagelifecycle.State{}) || err != ErrPageID {
			t.Fatalf("Decode ID precedence=(%+v,%v)", got, err)
		}
	}
	if got, err := EncodePage(56, 0, invalidState); got != nil || err != storagepagelifecycle.ErrState {
		t.Fatalf("Encode state error=(%v,%v)", got, err)
	}
}

func TestAliasedCellIdentityRefused(t *testing.T) {
	state := storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 2}
	page, err := EncodePage(56, 8, state)
	if err != nil {
		t.Fatal(err)
	}
	if got, err := DecodePage(page, 9); got != (storagepagelifecycle.State{}) || err != ErrCellPageID {
		t.Fatalf("aliased page=(%+v,%v), want zero state and ErrCellPageID", got, err)
	}
}

func TestInvalidLifecycleBoundaryRefused(t *testing.T) {
	invalid := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 1, Epoch: 1}
	if got, err := EncodePage(56, 0, invalid); got != nil || err != storagepagelifecycle.ErrState {
		t.Fatalf("invalid lifecycle=(%x,%v), want nil and ErrState", got, err)
	}
}

func TestAllZeroVacancyAndPaddingOrder(t *testing.T) {
	for _, width := range []int64{56, 64, 65_536} {
		page, err := EncodePage(width, 0, storagepagelifecycle.State{})
		if err != nil || len(page) != int(width) || !bytes.Equal(page, make([]byte, int(width))) {
			t.Fatalf("vacancy width %d=(%x,%v)", width, page, err)
		}
		state, err := DecodePage(page, 0)
		if err != nil || state != (storagepagelifecycle.State{}) {
			t.Fatalf("vacancy decode width %d=(%+v,%v)", width, state, err)
		}
	}
	state := storagepagelifecycle.State{Phase: storagepagelifecycle.Reserved, Generation: 1}
	valid, _ := EncodePage(64, 2, state)
	valid[63] = 1
	if got, err := DecodePage(valid, 2); got != (storagepagelifecycle.State{}) || err != ErrPadding {
		t.Fatalf("padding=(%+v,%v), want ErrPadding", got, err)
	}
	invalidState := payloadFor(2, storagepagelifecycle.State{Phase: storagepagelifecycle.Reserved})
	invalidState[16] = 0 // generation remains invalid
	page := wrapPayload(64, invalidState)
	page[63] = 1
	if got, err := DecodePage(page, 2); got != (storagepagelifecycle.State{}) || err != storagepagelifecycle.ErrState {
		t.Fatalf("state before padding=(%+v,%v), want lifecycle ErrState", got, err)
	}
}

func TestHeaderIdentityAndStatePrecedence(t *testing.T) {
	state := storagepagelifecycle.State{Phase: storagepagelifecycle.Reserved, Generation: 1}
	for _, mutate := range []struct {
		name  string
		index int
		value byte
	}{{"magic", 0, 'X'}, {"version", 4, 2}, {"phase-zero", 5, 0}, {"reserved", 6, 1}} {
		t.Run(mutate.name, func(t *testing.T) {
			payload := payloadFor(3, state)
			payload[mutate.index] = mutate.value
			page := wrapPayload(56, payload)
			if got, err := DecodePage(page, 3); got != (storagepagelifecycle.State{}) || err != ErrCellHeader {
				t.Fatalf("header=(%+v,%v), want ErrCellHeader", got, err)
			}
		})
	}
	aliased, err := EncodePage(56, 3, state)
	if err != nil {
		t.Fatal(err)
	}
	if got, err := DecodePage(aliased, 4); got != (storagepagelifecycle.State{}) || err != ErrCellPageID {
		t.Fatalf("alias=(%+v,%v), want ErrCellPageID", got, err)
	}
	badState := wrapPayload(56, payloadFor(3, storagepagelifecycle.State{Phase: storagepagelifecycle.Reserved}))
	if got, err := DecodePage(badState, 4); got != (storagepagelifecycle.State{}) || err != ErrCellPageID {
		t.Fatalf("identity before state=(%+v,%v), want ErrCellPageID", got, err)
	}
	if got, err := DecodePage(badState, 3); got != (storagepagelifecycle.State{}) || err != storagepagelifecycle.ErrState {
		t.Fatalf("invalid decoded state=(%+v,%v), want lifecycle ErrState", got, err)
	}
}

func TestFrameCodecErrorsArePreservedAndEveryFrameBitIsChecked(t *testing.T) {
	state := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 9, Epoch: 11, CommitLSN: 17}
	valid, err := EncodePage(56, 5, state)
	if err != nil {
		t.Fatal(err)
	}
	cases := []struct {
		name  string
		index int
		value byte
		want  error
	}{{"magic", 0, 'X', storagerecordframe.ErrMagic}, {"version", 4, 2, storagerecordframe.ErrVersion}, {"reserved", 5, 1, storagerecordframe.ErrReserved}, {"length", 8, 0, storagerecordframe.ErrPayloadLength}, {"checksum", 55, valid[55] ^ 1, storagerecordframe.ErrChecksum}}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			page := append([]byte(nil), valid...)
			page[test.index] = test.value
			if got, err := DecodePage(page, 5); got != (storagepagelifecycle.State{}) || err != test.want {
				t.Fatalf("lower frame error=(%+v,%v), want %v", got, err, test.want)
			}
		})
	}
	for bit := 0; bit < 56*8; bit++ {
		page := append([]byte(nil), valid...)
		page[bit/8] ^= 1 << uint(bit%8)
		if got, err := DecodePage(page, 5); err == nil || got != (storagepagelifecycle.State{}) {
			t.Fatalf("single frame bit %d was accepted: (%+v,%v)", bit, got, err)
		}
	}
}

func TestFiniteEncodeDecodeProductMatchesBinaryModel(t *testing.T) {
	widths := []int64{55, 56, 57, 64, 65_536, 65_537}
	ids := []int64{-1, 0, 1, testMaxPageID, testMaxPageID + 1}
	states := []storagepagelifecycle.State{
		{},
		{Phase: storagepagelifecycle.Reserved, Generation: 1},
		{Phase: storagepagelifecycle.Live, Generation: modelMaxScalar},
		{Phase: storagepagelifecycle.Retired, Generation: 1, Epoch: 1, CommitLSN: 1},
		{Phase: storagepagelifecycle.Reusable, Generation: 4},
		{Phase: storagepagelifecycle.Reserved},
		{Phase: storagepagelifecycle.Retired, Generation: 1, Epoch: modelMaxScalar + 1, CommitLSN: 1},
	}
	for _, width := range widths {
		for _, id := range ids {
			for _, state := range states {
				got, gotErr := EncodePage(width, id, state)
				want, wantErr := modelEncode(width, id, state)
				if !modelError(gotErr, wantErr) || !bytes.Equal(got, want) {
					t.Fatalf("finite encode (%d,%d,%+v) differs: err=%v want=%v", width, id, state, gotErr, wantErr)
				}
				if gotErr == nil {
					decoded, decodeErr := DecodePage(got, id)
					if decodeErr != nil || decoded != state {
						t.Fatalf("finite round trip (%d,%d,%+v)=(%+v,%v)", width, id, state, decoded, decodeErr)
					}
				}
			}
		}
	}
}

func fuzzState(input []byte) storagepagelifecycle.State {
	var padded [40]byte
	copy(padded[:], input)
	return storagepagelifecycle.State{
		Phase:      storagepagelifecycle.Phase(padded[0]),
		Generation: binary.LittleEndian.Uint64(padded[8:16]),
		Epoch:      binary.LittleEndian.Uint64(padded[16:24]),
		CommitLSN:  binary.LittleEndian.Uint64(padded[24:32]),
	}
}

func FuzzEncodeDecodeAgainstIndependentModel(f *testing.F) {
	for _, state := range []storagepagelifecycle.State{
		{},
		{Phase: storagepagelifecycle.Reserved, Generation: 1},
		{Phase: storagepagelifecycle.Live, Generation: modelMaxScalar},
		{Phase: storagepagelifecycle.Retired, Generation: 7, Epoch: 11, CommitLSN: 13},
		{Phase: storagepagelifecycle.Reusable, Generation: modelMaxScalar},
		{Phase: storagepagelifecycle.Reserved},
	} {
		page, _ := modelEncode(56, 0, state)
		f.Add(page)
	}
	f.Add(make([]byte, 56))
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 1_024 {
			t.Skip()
		}
		state, wantDecodeErr := modelDecode(input, 0)
		gotState, gotDecodeErr := DecodePage(input, 0)
		if gotState != state || !modelError(gotDecodeErr, wantDecodeErr) {
			t.Fatalf("decode input=%x got=(%+v,%v) want=(%+v,%v)", input, gotState, gotDecodeErr, state, wantDecodeErr)
		}
		fields := fuzzState(input)
		pageID := int64(0)
		if len(input) >= 8 {
			pageID = int64(binary.LittleEndian.Uint64(input[:8]))
		}
		width := int64(56 + int(inputByte(input, 40))%16)
		if inputByte(input, 40)%16 == 0 {
			width = 55
		} else if inputByte(input, 40)%16 == 1 {
			width = 65_536
		}
		gotPage, gotEncodeErr := EncodePage(width, pageID, fields)
		wantPage, wantEncodeErr := modelEncode(width, pageID, fields)
		if !modelError(gotEncodeErr, wantEncodeErr) || !bytes.Equal(gotPage, wantPage) {
			t.Fatalf("encode input=%x width=%d pageID=%d state=%+v got=(%x,%v) want=(%x,%v)", input, width, pageID, fields, gotPage, gotEncodeErr, wantPage, wantEncodeErr)
		}
	})
}

func inputByte(input []byte, index int) byte {
	if index >= len(input) {
		return 0
	}
	return input[index]
}
