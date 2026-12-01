package storagewalwitnesspage

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math/rand"
	"testing"

	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
	storagewalcommitwitness "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
)

const pageTestMaximum uint64 = 9_007_199_254_740_991

func pageOracleCRC32C(data []byte) uint32 {
	crc := ^uint32(0)
	for _, value := range data {
		crc ^= uint32(value)
		for bit := 0; bit < 8; bit++ {
			if crc&1 != 0 {
				crc = crc>>1 ^ 0x82f63b78
			} else {
				crc >>= 1
			}
		}
	}
	return ^crc
}

func pageOracleFrame(payload []byte) []byte {
	frame := make([]byte, 12+len(payload)+4)
	copy(frame[:4], "DBRF")
	frame[4] = 1
	binary.LittleEndian.PutUint32(frame[8:12], uint32(len(payload)))
	copy(frame[12:], payload)
	binary.LittleEndian.PutUint32(frame[len(frame)-4:], pageOracleCRC32C(frame[:len(frame)-4]))
	return frame
}

func pageOracleWitnessFrame(witness storagewalcommitwitness.Witness) []byte {
	payload := make([]byte, 28)
	payload[0] = 4
	binary.LittleEndian.PutUint64(payload[4:12], witness.LSN)
	binary.LittleEndian.PutUint64(payload[12:20], witness.TxID)
	binary.LittleEndian.PutUint64(payload[20:28], witness.CommitLSN)
	return pageOracleFrame(payload)
}

func pageOracleEncode(pageBytes int64, witness storagewalcommitwitness.Witness) ([]byte, error) {
	if pageBytes < storagewalpageslot.MinPageBytes || pageBytes > storagewalpageslot.MaxPageBytes {
		return nil, storagewalpageslot.ErrPageSize
	}
	if witness.LSN == 0 || witness.LSN > pageTestMaximum {
		return nil, storagewalcommitwitness.ErrLSN
	}
	if witness.TxID == 0 || witness.TxID > pageTestMaximum {
		return nil, storagewalcommitwitness.ErrTxID
	}
	if witness.CommitLSN == 0 || witness.CommitLSN > pageTestMaximum || witness.CommitLSN+1 != witness.LSN {
		return nil, storagewalcommitwitness.ErrCommitLSN
	}
	frame := pageOracleWitnessFrame(witness)
	if len(frame) < 44 || int64(len(frame)+4) > pageBytes {
		return nil, storagewalpageslot.ErrSlotFrameLength
	}
	page := make([]byte, int(pageBytes))
	binary.LittleEndian.PutUint32(page[:4], uint32(len(frame)))
	copy(page[4:], frame)
	return page, nil
}

func modelFrameDecode(frame []byte) ([]byte, error) {
	if len(frame) < 16 || len(frame) > 65_536 {
		return nil, storagerecordframe.ErrFrameSize
	}
	if string(frame[:4]) != "DBRF" {
		return nil, storagerecordframe.ErrMagic
	}
	if frame[4] != 1 {
		return nil, storagerecordframe.ErrVersion
	}
	if frame[5] != 0 || frame[6] != 0 || frame[7] != 0 {
		return nil, storagerecordframe.ErrReserved
	}
	length := binary.LittleEndian.Uint32(frame[8:12])
	if length != uint32(len(frame)-16) {
		return nil, storagerecordframe.ErrPayloadLength
	}
	payloadEnd := 12 + int(length)
	if binary.LittleEndian.Uint32(frame[payloadEnd:]) != pageOracleCRC32C(frame[:payloadEnd]) {
		return nil, storagerecordframe.ErrChecksum
	}
	return append([]byte(nil), frame[12:payloadEnd]...), nil
}

func modelWitnessDecode(frame []byte) (storagewalcommitwitness.Witness, error) {
	payload, err := modelFrameDecode(frame)
	if err != nil {
		return storagewalcommitwitness.Witness{}, err
	}
	if len(payload) != 28 {
		return storagewalcommitwitness.Witness{}, storagewalcommitwitness.ErrPayloadSize
	}
	if payload[0] != 4 {
		return storagewalcommitwitness.Witness{}, storagewalcommitwitness.ErrKind
	}
	if payload[1] != 0 || payload[2] != 0 || payload[3] != 0 {
		return storagewalcommitwitness.Witness{}, storagewalcommitwitness.ErrReserved
	}
	witness := storagewalcommitwitness.Witness{
		LSN:       binary.LittleEndian.Uint64(payload[4:12]),
		TxID:      binary.LittleEndian.Uint64(payload[12:20]),
		CommitLSN: binary.LittleEndian.Uint64(payload[20:28]),
	}
	if witness.LSN == 0 || witness.LSN > pageTestMaximum {
		return storagewalcommitwitness.Witness{}, storagewalcommitwitness.ErrLSN
	}
	if witness.TxID == 0 || witness.TxID > pageTestMaximum {
		return storagewalcommitwitness.Witness{}, storagewalcommitwitness.ErrTxID
	}
	if witness.CommitLSN == 0 || witness.CommitLSN > pageTestMaximum || witness.CommitLSN+1 != witness.LSN {
		return storagewalcommitwitness.Witness{}, storagewalcommitwitness.ErrCommitLSN
	}
	return witness, nil
}

func modelDecodePage(page []byte) (storagewalcommitwitness.Witness, bool, error) {
	if len(page) < storagewalpageslot.MinPageBytes || len(page) > storagewalpageslot.MaxPageBytes {
		return storagewalcommitwitness.Witness{}, false, storagewalpageslot.ErrPageSize
	}
	frameLength := binary.LittleEndian.Uint32(page[:4])
	if frameLength == 0 {
		for _, value := range page[4:] {
			if value != 0 {
				return storagewalcommitwitness.Witness{}, false, storagewalpageslot.ErrVacantPageContents
			}
		}
		return storagewalcommitwitness.Witness{}, false, nil
	}
	if frameLength < 44 || frameLength > uint32(len(page)-4) {
		return storagewalcommitwitness.Witness{}, false, storagewalpageslot.ErrSlotFrameLength
	}
	frameEnd := 4 + int(frameLength)
	witness, err := modelWitnessDecode(page[4:frameEnd])
	if err != nil {
		return storagewalcommitwitness.Witness{}, false, err
	}
	for _, value := range page[frameEnd:] {
		if value != 0 {
			return storagewalcommitwitness.Witness{}, false, storagewalpageslot.ErrPadding
		}
	}
	return witness, true, nil
}

func TestExactPagesMatchIndependentSerializer(t *testing.T) {
	witness := storagewalcommitwitness.Witness{LSN: 12, TxID: 4, CommitLSN: 11}
	for _, pageBytes := range []int64{48, 112, storagewalpageslot.MaxPageBytes} {
		got, err := EncodePage(pageBytes, witness)
		if err != nil {
			t.Fatalf("EncodePage(%d): %v", pageBytes, err)
		}
		want, err := pageOracleEncode(pageBytes, witness)
		if err != nil || !bytes.Equal(got, want) {
			t.Fatalf("page width %d mismatch, oracle error %v", pageBytes, err)
		}
		decoded, present, err := DecodePage(want)
		if err != nil || !present || decoded != witness {
			t.Fatalf("DecodePage(%d) = %+v/%t/%v", pageBytes, decoded, present, err)
		}
	}
}

func TestEncodeWidthBeforeWitnessAndLowerErrors(t *testing.T) {
	if page, err := EncodePage(storagewalpageslot.MinPageBytes-1, storagewalcommitwitness.Witness{}); page != nil || !errors.Is(err, storagewalpageslot.ErrPageSize) {
		t.Fatalf("width precedence = %x/%v", page, err)
	}
	if page, err := EncodePage(48, storagewalcommitwitness.Witness{}); page != nil || !errors.Is(err, storagewalcommitwitness.ErrLSN) {
		t.Fatalf("witness error not preserved = %x/%v", page, err)
	}
	if page, err := EncodePage(storagewalpageslot.MaxPageBytes+1, storagewalcommitwitness.Witness{LSN: 2, TxID: 1, CommitLSN: 1}); page != nil || !errors.Is(err, storagewalpageslot.ErrPageSize) {
		t.Fatalf("maximum width = %x/%v", page, err)
	}
}

func TestVacancyAndWidthPrecedence(t *testing.T) {
	t.Run("vacant_minimum", func(t *testing.T) {
		got, present, err := DecodePage(make([]byte, storagewalpageslot.MinPageBytes))
		if got != (storagewalcommitwitness.Witness{}) || present || err != nil {
			t.Fatalf("vacant = %+v/%t/%v", got, present, err)
		}
	})
	t.Run("vacant_maximum", func(t *testing.T) {
		got, present, err := DecodePage(make([]byte, storagewalpageslot.MaxPageBytes))
		if got != (storagewalcommitwitness.Witness{}) || present || err != nil {
			t.Fatalf("vacant = %+v/%t/%v", got, present, err)
		}
	})
	t.Run("nonzero_vacancy", func(t *testing.T) {
		page := make([]byte, 48)
		page[47] = 1
		got, present, err := DecodePage(page)
		if got != (storagewalcommitwitness.Witness{}) || present || !errors.Is(err, storagewalpageslot.ErrVacantPageContents) {
			t.Fatalf("nonzero vacancy = %+v/%t/%v", got, present, err)
		}
	})
	t.Run("width_before_contents", func(t *testing.T) {
		page := make([]byte, storagewalpageslot.MinPageBytes-1)
		binary.LittleEndian.PutUint32(page[:4], 1)
		got, present, err := DecodePage(page)
		if got != (storagewalcommitwitness.Witness{}) || present || !errors.Is(err, storagewalpageslot.ErrPageSize) {
			t.Fatalf("width before contents = %+v/%t/%v", got, present, err)
		}
	})
}

func TestFrameAndPaddingPrecedence(t *testing.T) {
	t.Run("short_frame_before_padding", func(t *testing.T) {
		page := make([]byte, 48)
		binary.LittleEndian.PutUint32(page[:4], 43)
		page[47] = 1
		got, present, err := DecodePage(page)
		if got != (storagewalcommitwitness.Witness{}) || present || !errors.Is(err, storagewalpageslot.ErrSlotFrameLength) {
			t.Fatalf("short frame = %+v/%t/%v", got, present, err)
		}
	})
	t.Run("too_long_frame_before_padding", func(t *testing.T) {
		page := make([]byte, 48)
		binary.LittleEndian.PutUint32(page[:4], 45)
		page[47] = 1
		got, present, err := DecodePage(page)
		if got != (storagewalcommitwitness.Witness{}) || present || !errors.Is(err, storagewalpageslot.ErrSlotFrameLength) {
			t.Fatalf("too-long frame = %+v/%t/%v", got, present, err)
		}
	})
	t.Run("padding", func(t *testing.T) {
		page, err := EncodePage(112, storagewalcommitwitness.Witness{LSN: 12, TxID: 4, CommitLSN: 11})
		if err != nil {
			t.Fatal(err)
		}
		page[48] = 1
		got, present, err := DecodePage(page)
		if got != (storagewalcommitwitness.Witness{}) || present || !errors.Is(err, storagewalpageslot.ErrPadding) {
			t.Fatalf("padding = %+v/%t/%v", got, present, err)
		}
	})
	t.Run("witness_error_before_padding", func(t *testing.T) {
		frame := pageOracleFrame(make([]byte, 28))
		page := make([]byte, 112)
		binary.LittleEndian.PutUint32(page[:4], uint32(len(frame)))
		copy(page[4:], frame)
		page[48] = 1
		got, present, err := DecodePage(page)
		if got != (storagewalcommitwitness.Witness{}) || present || !errors.Is(err, storagewalcommitwitness.ErrKind) {
			t.Fatalf("witness error did not precede padding = %+v/%t/%v", got, present, err)
		}
	})
	t.Run("lower_frame_checksum_before_padding", func(t *testing.T) {
		page, err := EncodePage(112, storagewalcommitwitness.Witness{LSN: 12, TxID: 4, CommitLSN: 11})
		if err != nil {
			t.Fatal(err)
		}
		page[47] ^= 1
		page[60] = 1
		got, present, err := DecodePage(page)
		if got != (storagewalcommitwitness.Witness{}) || present || !errors.Is(err, storagerecordframe.ErrChecksum) {
			t.Fatalf("lower checksum did not precede padding = %+v/%t/%v", got, present, err)
		}
	})
}

func TestEvery112ByteWritePrefixMatchesModel(t *testing.T) {
	witness := storagewalcommitwitness.Witness{LSN: 12, TxID: 4, CommitLSN: 11}
	complete, err := EncodePage(112, witness)
	if err != nil {
		t.Fatal(err)
	}
	for prefix := 0; prefix <= len(complete); prefix++ {
		image := make([]byte, len(complete))
		copy(image, complete[:prefix])
		got, present, err := DecodePage(image)
		want, wantPresent, wantErr := modelDecodePage(image)
		if !errors.Is(err, wantErr) || present != wantPresent || got != want {
			t.Fatalf("prefix %d = %+v/%t/%v, model %+v/%t/%v", prefix, got, present, err, want, wantPresent, wantErr)
		}
		if prefix == 0 && (err != nil || present) {
			t.Fatalf("empty prefix should be vacancy, got %+v/%t/%v", got, present, err)
		}
		if prefix >= 48 && (err != nil || !present || got != witness) {
			t.Fatalf("complete frame at prefix %d should decode, got %+v/%t/%v", prefix, got, present, err)
		}
	}
}

func TestLegacyTransactionFrameReturnsWitnessKindError(t *testing.T) {
	frame, err := storagewalrecord.Encode(storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 1})
	if err != nil {
		t.Fatal(err)
	}
	page := make([]byte, 48)
	binary.LittleEndian.PutUint32(page[:4], uint32(len(frame)))
	copy(page[4:], frame)
	got, present, err := DecodePage(page)
	if got != (storagewalcommitwitness.Witness{}) || present || !errors.Is(err, storagewalcommitwitness.ErrKind) {
		t.Fatalf("legacy transaction frame = %+v/%t/%v", got, present, err)
	}
}

func TestPageAndDecodedInputsAreDetached(t *testing.T) {
	witness := storagewalcommitwitness.Witness{LSN: 12, TxID: 4, CommitLSN: 11}
	page, err := EncodePage(112, witness)
	if err != nil {
		t.Fatal(err)
	}
	want := append([]byte(nil), page...)
	page[0] ^= 0xff
	second, err := EncodePage(112, witness)
	if err != nil || !bytes.Equal(second, want) {
		t.Fatalf("second page differs: err=%v", err)
	}
	input := append([]byte(nil), second...)
	got, present, err := DecodePage(input)
	if err != nil || !present || got != witness || !bytes.Equal(input, second) {
		t.Fatalf("decode changed input or witness: %+v/%t/%v", got, present, err)
	}
}

func TestGuidedPageOperations(t *testing.T) {
	rng := rand.New(rand.NewSource(0x12d6b2a))
	for index := 0; index < 100_000; index++ {
		pageBytes := int64(48 + rng.Intn(81))
		if index%11 == 0 {
			pageBytes = int64(rng.Intn(48))
		}
		lsn := uint64(rng.Intn(2000) + 1)
		witness := storagewalcommitwitness.Witness{LSN: lsn, TxID: uint64(rng.Intn(2000) + 1), CommitLSN: lsn - 1}
		if index%5 == 0 {
			witness.CommitLSN = lsn
		}
		got, err := EncodePage(pageBytes, witness)
		want, wantErr := pageOracleEncode(pageBytes, witness)
		if !errors.Is(err, wantErr) || (wantErr == nil && !bytes.Equal(got, want)) || (wantErr != nil && got != nil) {
			t.Fatalf("iteration %d EncodePage(%d,%+v) differs from model: %v/%v", index, pageBytes, witness, err, wantErr)
		}
		if index%2 == 0 {
			arbitrary := make([]byte, rng.Intn(129))
			_, _ = rng.Read(arbitrary)
			if len(arbitrary) >= storagewalpageslot.MinPageBytes && len(arbitrary) <= 128 {
				actual, actualPresent, actualErr := DecodePage(arbitrary)
				model, modelPresent, modelErr := modelDecodePage(arbitrary)
				if !errors.Is(actualErr, modelErr) || actualPresent != modelPresent || actual != model {
					t.Fatalf("iteration %d DecodePage differs from model: %+v/%t/%v vs %+v/%t/%v", index, actual, actualPresent, actualErr, model, modelPresent, modelErr)
				}
			}
		}
	}
}

func FuzzWitnessPages(f *testing.F) {
	witness := storagewalcommitwitness.Witness{LSN: 12, TxID: 4, CommitLSN: 11}
	page, _ := pageOracleEncode(112, witness)
	f.Add(int64(112), witness.LSN, witness.TxID, witness.CommitLSN, page)
	f.Add(int64(48), uint64(1), uint64(1), uint64(0), make([]byte, 48))
	f.Fuzz(func(t *testing.T, pageBytes int64, lsn, txID, commitLSN uint64, input []byte) {
		if len(input) > 256 {
			t.Skip()
		}
		witness := storagewalcommitwitness.Witness{LSN: lsn, TxID: txID, CommitLSN: commitLSN}
		actual, actualErr := EncodePage(pageBytes, witness)
		model, modelErr := pageOracleEncode(pageBytes, witness)
		if !errors.Is(actualErr, modelErr) || (modelErr == nil && !bytes.Equal(actual, model)) || (modelErr != nil && actual != nil) {
			t.Fatalf("EncodePage differs from model: %v/%v", actualErr, modelErr)
		}
		actualPage, actualPresent, actualErr := DecodePage(input)
		modelPage, modelPresent, modelErr := modelDecodePage(input)
		if !errors.Is(actualErr, modelErr) || actualPresent != modelPresent || actualPage != modelPage {
			t.Fatalf("DecodePage differs from model: %+v/%t/%v vs %+v/%t/%v", actualPage, actualPresent, actualErr, modelPage, modelPresent, modelErr)
		}
	})
}
