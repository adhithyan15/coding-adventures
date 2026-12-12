package storagewalcommitwitness

import (
	"encoding/binary"
	"errors"
	"hash/crc32"
	"math"
	"math/rand"
	"testing"

	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
)

const testMaxPortable uint64 = 9_007_199_254_740_991

func oracleCRC32C(data []byte) uint32 {
	crc := uint32(math.MaxUint32)
	for _, b := range data {
		crc ^= uint32(b)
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

func oracleFrame(payload []byte) []byte {
	frame := make([]byte, 12+len(payload)+4)
	copy(frame[:4], "DBRF")
	frame[4] = 1
	binary.LittleEndian.PutUint32(frame[8:12], uint32(len(payload)))
	copy(frame[12:], payload)
	binary.LittleEndian.PutUint32(frame[len(frame)-4:], oracleCRC32C(frame[:len(frame)-4]))
	return frame
}

func oracleWitnessPayload(w Witness) []byte {
	payload := make([]byte, 28)
	payload[0] = 4
	binary.LittleEndian.PutUint64(payload[4:12], w.LSN)
	binary.LittleEndian.PutUint64(payload[12:20], w.TxID)
	binary.LittleEndian.PutUint64(payload[20:28], w.CommitLSN)
	return payload
}

func TestPortableWitnessFrameMatchesIndependentBytes(t *testing.T) {
	if oracleCRC32C([]byte("DBRF independent checksum witness")) != crc32.Checksum([]byte("DBRF independent checksum witness"), crc32.MakeTable(crc32.Castagnoli)) {
		t.Fatal("bitwise CRC32C oracle disagrees with the admitted lower checksum")
	}
	for _, witness := range []Witness{
		{LSN: 2, TxID: 1, CommitLSN: 1},
		{LSN: 12, TxID: 1003, CommitLSN: 11},
		{LSN: testMaxPortable, TxID: testMaxPortable, CommitLSN: testMaxPortable - 1},
	} {
		got, err := Encode(witness)
		if err != nil {
			t.Fatalf("Encode(%+v): %v", witness, err)
		}
		want := oracleFrame(oracleWitnessPayload(witness))
		if string(got) != string(want) {
			t.Fatalf("frame for %+v = %x, want %x", witness, got, want)
		}
		decoded, err := Decode(want)
		if err != nil || decoded != witness {
			t.Fatalf("Decode(%x) = %+v/%v, want %+v", want, decoded, err, witness)
		}
	}
}

func TestEncodeFieldPrecedence(t *testing.T) {
	for _, tc := range []struct {
		name string
		in   Witness
		want error
	}{
		{"lsn_before_tx_and_commit", Witness{}, ErrLSN},
		{"txid_before_commit", Witness{LSN: 2}, ErrTxID},
		{"commit_rank_adjacent", Witness{LSN: 3, TxID: 1, CommitLSN: 1}, ErrCommitLSN},
		{"commit_rank_zero", Witness{LSN: 1, TxID: 1}, ErrCommitLSN},
		{"lsn_over_ceiling", Witness{LSN: testMaxPortable + 1, TxID: 1, CommitLSN: testMaxPortable}, ErrLSN},
		{"txid_over_ceiling", Witness{LSN: 2, TxID: testMaxPortable + 1, CommitLSN: 1}, ErrTxID},
		{"commit_over_ceiling", Witness{LSN: 2, TxID: 1, CommitLSN: testMaxPortable + 1}, ErrCommitLSN},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Encode(tc.in)
			if !errors.Is(err, tc.want) || got != nil {
				t.Fatalf("Encode(%+v) = %x/%v, want nil/%v", tc.in, got, err, tc.want)
			}
		})
	}
}

func TestDecodeStructureAndFieldPrecedence(t *testing.T) {
	t.Run("lower-frame-first", func(t *testing.T) {
		if got, err := Decode([]byte("x")); got != (Witness{}) || !errors.Is(err, storagerecordframe.ErrFrameSize) {
			t.Fatalf("Decode(short) = %+v/%v", got, err)
		}
	})
	t.Run("payload-size", func(t *testing.T) {
		got, err := Decode(oracleFrame(make([]byte, 27)))
		if got != (Witness{}) || !errors.Is(err, ErrPayloadSize) {
			t.Fatalf("Decode(short payload) = %+v/%v", got, err)
		}
	})
	t.Run("kind", func(t *testing.T) {
		payload := make([]byte, 28)
		payload[0] = 3
		payload[1] = 1 // kind precedes reserved bytes
		got, err := Decode(oracleFrame(payload))
		if got != (Witness{}) || !errors.Is(err, ErrKind) {
			t.Fatalf("Decode(wrong kind) = %+v/%v", got, err)
		}
	})
	t.Run("reserved", func(t *testing.T) {
		payload := oracleWitnessPayload(Witness{LSN: 3, TxID: 2, CommitLSN: 2})
		payload[1] = 1
		got, err := Decode(oracleFrame(payload))
		if got != (Witness{}) || !errors.Is(err, ErrReserved) {
			t.Fatalf("Decode(reserved) = %+v/%v", got, err)
		}
	})
	for _, tc := range []struct {
		name string
		w    Witness
		want error
	}{
		{"lsn_before_tx_and_commit", Witness{}, ErrLSN},
		{"txid_before_commit", Witness{LSN: 2}, ErrTxID},
		{"commit_rank_adjacent", Witness{LSN: 3, TxID: 1, CommitLSN: 1}, ErrCommitLSN},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Decode(oracleFrame(oracleWitnessPayload(tc.w)))
			if got != (Witness{}) || !errors.Is(err, tc.want) {
				t.Fatalf("Decode(%+v) = %+v/%v, want zero/%v", tc.w, got, err, tc.want)
			}
		})
	}
}

func TestEverySingleBitFrameDamageIsRefused(t *testing.T) {
	original, err := Encode(Witness{LSN: 12, TxID: 4, CommitLSN: 11})
	if err != nil {
		t.Fatal(err)
	}
	for offset := range original {
		for bit := uint(0); bit < 8; bit++ {
			mutated := append([]byte(nil), original...)
			mutated[offset] ^= 1 << bit
			got, err := Decode(mutated)
			if err == nil || got != (Witness{}) {
				t.Fatalf("single-bit change at %d/%d accepted as %+v", offset, bit, got)
			}
		}
	}
}

func TestEveryTruncationBoundaryIsRefused(t *testing.T) {
	frame, err := Encode(Witness{LSN: 2, TxID: 1, CommitLSN: 1})
	if err != nil {
		t.Fatal(err)
	}
	for length := 0; length < len(frame); length++ {
		got, err := Decode(frame[:length])
		if err == nil || got != (Witness{}) {
			t.Fatalf("truncation %d accepted as %+v", length, got)
		}
	}
}

func TestLegacyWALCodecRetainsKindRefusal(t *testing.T) {
	frame, err := Encode(Witness{LSN: 2, TxID: 1, CommitLSN: 1})
	if err != nil {
		t.Fatal(err)
	}
	if record, err := storagewalrecord.Decode(frame); record.Kind != 0 || record.LSN != 0 || record.TxID != 0 || record.PageID != 0 || record.Image != nil || !errors.Is(err, storagewalrecord.ErrKind) {
		t.Fatalf("legacy Decode(witness) = %+v/%v, want zero/ErrKind", record, err)
	}
}

func TestEncodedFrameIsDetached(t *testing.T) {
	witness := Witness{LSN: 2, TxID: 1, CommitLSN: 1}
	first, err := Encode(witness)
	if err != nil {
		t.Fatal(err)
	}
	want := oracleFrame(oracleWitnessPayload(witness))
	first[0] ^= 0xff
	second, err := Encode(witness)
	if err != nil || string(second) != string(want) {
		t.Fatalf("second Encode = %x/%v, want %x", second, err, want)
	}
}

func TestGuidedWitnessInputs(t *testing.T) {
	const iterations = 100_000
	rng := rand.New(rand.NewSource(0x12d6b1))
	for index := 0; index < iterations; index++ {
		lsn := uint64(rng.Int63n(int64(testMaxPortable))) + 1
		witness := Witness{
			LSN:       lsn,
			TxID:      uint64(rng.Int63n(int64(testMaxPortable))) + 1,
			CommitLSN: lsn - 1,
		}
		if index%7 == 0 {
			witness.CommitLSN = lsn
		}
		got, err := Encode(witness)
		wantErr := error(nil)
		if witness.CommitLSN == 0 || witness.CommitLSN+1 != witness.LSN {
			wantErr = ErrCommitLSN
		}
		if !errors.Is(err, wantErr) || (wantErr != nil && got != nil) {
			t.Fatalf("iteration %d Encode(%+v) = %x/%v, want %v", index, witness, got, err, wantErr)
		}
		if wantErr == nil {
			want := oracleFrame(oracleWitnessPayload(witness))
			if string(got) != string(want) {
				t.Fatalf("iteration %d frame mismatch", index)
			}
			decoded, decodeErr := Decode(got)
			if decodeErr != nil || decoded != witness {
				t.Fatalf("iteration %d decode = %+v/%v", index, decoded, decodeErr)
			}
		}
	}
}

func FuzzWitnessFrame(f *testing.F) {
	f.Add(uint64(12), uint64(4), uint64(11))
	f.Add(uint64(1), uint64(1), uint64(0))
	f.Add(uint64(2), testMaxPortable, uint64(1))
	f.Fuzz(func(t *testing.T, lsn, txID, commitLSN uint64) {
		witness := Witness{LSN: lsn, TxID: txID, CommitLSN: commitLSN}
		got, err := Encode(witness)
		valid := lsn > 0 && lsn <= testMaxPortable && txID > 0 && txID <= testMaxPortable && commitLSN > 0 && commitLSN <= testMaxPortable && commitLSN+1 == lsn
		if valid {
			if err != nil || string(got) != string(oracleFrame(oracleWitnessPayload(witness))) {
				t.Fatalf("valid input %+v encoded %x/%v", witness, got, err)
			}
			decoded, decodeErr := Decode(got)
			if decodeErr != nil || decoded != witness {
				t.Fatalf("valid input %+v decoded %+v/%v", witness, decoded, decodeErr)
			}
			return
		}
		want := error(ErrLSN)
		if lsn > 0 && lsn <= testMaxPortable {
			want = ErrTxID
			if txID > 0 && txID <= testMaxPortable {
				want = ErrCommitLSN
			}
		}
		if !errors.Is(err, want) || got != nil {
			t.Fatalf("invalid input %+v encoded %x/%v, want %v", witness, got, err, want)
		}
	})
}

func TestWitnessPortableBoundaryIsExact(t *testing.T) {
	witness := Witness{LSN: testMaxPortable, TxID: 1, CommitLSN: testMaxPortable - 1}
	frame, err := Encode(witness)
	if err != nil {
		t.Fatal(err)
	}
	got, err := Decode(frame)
	if err != nil || got != witness {
		t.Fatalf("max boundary decode = %+v/%v", got, err)
	}
}
