package ftlcheckpointleaderaseintentrecord_test

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"math"
	"math/rand"
	"reflect"
	"testing"

	ftlleadintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-lead-erase-intent-record"
)

const (
	goldenMin       = "46544c520100000101000000000000000200000000000000000000000000000001000000000000000000000000000000a8b77515"
	goldenWide      = "46544c5201017f80ffffffffffffffffffffffffffffffffffffffffffff1f00010000000000000000000000000000800024147c"
	goldenUnaligned = "46544c520101050908070605040302018877665544332211070605040302010081010000000000000000000000000000a7fb1ec0"
)

func TestReferenceFramesAndIndependentCRC(t *testing.T) {
	if got := bitwiseCRC32C([]byte("123456789")); got != 0xe3069283 {
		t.Fatalf("independent CRC-32C check string=%08x, want e3069283", got)
	}
	cases := []struct {
		name   string
		record ftlleadintent.Record
		golden string
	}{
		{"minimum", ftlleadintent.Record{Bank: 0, Block: 0, Sequence: 1, SuccessorGeneration: 2, Stale: []bool{true}}, goldenMin},
		{"maximum width and uint64 values", ftlleadintent.Record{Bank: 1, Block: 127, Sequence: math.MaxUint64, SuccessorGeneration: math.MaxUint64, PriorCompletedErases: uint64(1<<53 - 1), Stale: maskAt(128, 0, 127)}, goldenWide},
		{"unaligned mask", ftlleadintent.Record{Bank: 1, Block: 5, Sequence: 0x0102030405060708, SuccessorGeneration: 0x1122334455667788, PriorCompletedErases: 0x0001020304050607, Stale: []bool{true, false, false, false, false, false, false, true, true}}, goldenUnaligned},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			want, err := hex.DecodeString(test.golden)
			if err != nil || len(want) != ftlleadintent.FrameSize {
				t.Fatalf("invalid pinned vector: len=%d err=%v", len(want), err)
			}
			got, err := ftlleadintent.Encode(test.record)
			if err != nil || !bytes.Equal(got[:], want) {
				t.Fatalf("Encode=%x/%v want %x", got, err, want)
			}
			if modeled := modelEncode(test.record); !bytes.Equal(got[:], modeled[:]) {
				t.Fatalf("independent model=%x runtime=%x", modeled, got)
			}
			if crc := binary.LittleEndian.Uint32(got[48:]); crc != bitwiseCRC32C(got[:48]) {
				t.Fatalf("checksum=%08x independent CRC=%08x", crc, bitwiseCRC32C(got[:48]))
			}
			decoded, err := ftlleadintent.Decode(want)
			if err != nil || !reflect.DeepEqual(decoded, test.record) {
				t.Fatalf("Decode=%+v/%v want %+v", decoded, err, test.record)
			}
			reencoded, err := ftlleadintent.Encode(decoded)
			if err != nil || !bytes.Equal(reencoded[:], want) {
				t.Fatalf("reencode=%x/%v want %x", reencoded, err, want)
			}
		})
	}
}

func TestEverySmallNonemptyMaskMatchesIndependentModel(t *testing.T) {
	checked := 0
	for width := 1; width <= 8; width++ {
		for mask := 1; mask < 1<<width; mask++ {
			record := ftlleadintent.Record{
				Bank: uint8(width % 2), Block: int64(width - 1), Sequence: uint64(mask),
				SuccessorGeneration: uint64(width + 1), PriorCompletedErases: uint64(width - 1),
				Stale: boolMask(width, mask),
			}
			got, err := ftlleadintent.Encode(record)
			if err != nil {
				t.Fatalf("width=%d mask=%x Encode: %v", width, mask, err)
			}
			want := modelEncode(record)
			if !bytes.Equal(got[:], want[:]) {
				t.Fatalf("width=%d mask=%x got=%x model=%x", width, mask, got, want)
			}
			decoded, err := ftlleadintent.Decode(got[:])
			if err != nil || !reflect.DeepEqual(decoded, record) {
				t.Fatalf("width=%d mask=%x Decode=%+v/%v", width, mask, decoded, err)
			}
			checked++
		}
	}
	if checked != 502 {
		t.Fatalf("checked %d masks, want 502", checked)
	}
}

func TestEncodeRefusalOrderAndZeroFrame(t *testing.T) {
	cases := []struct {
		name   string
		record ftlleadintent.Record
		want   error
	}{
		{"bank first", ftlleadintent.Record{Bank: 2, Block: -1, Sequence: 0, Stale: make([]bool, 129)}, ftlleadintent.ErrBank},
		{"negative block", ftlleadintent.Record{Block: -1, Stale: []bool{true}}, ftlleadintent.ErrBlock},
		{"block before page count", ftlleadintent.Record{Block: 128, Stale: make([]bool, 129)}, ftlleadintent.ErrBlock},
		{"page count before sequence", ftlleadintent.Record{Stale: make([]bool, 129)}, ftlleadintent.ErrPageCount},
		{"sequence before generation", ftlleadintent.Record{Sequence: 0, SuccessorGeneration: 1, Stale: []bool{true}}, ftlleadintent.ErrSequence},
		{"generation before prior wear", ftlleadintent.Record{Sequence: 1, SuccessorGeneration: 1, PriorCompletedErases: uint64(1<<53-1) + 1, Stale: []bool{true}}, ftlleadintent.ErrSuccessorGeneration},
		{"wear before empty stale", ftlleadintent.Record{Sequence: 1, SuccessorGeneration: 2, PriorCompletedErases: uint64(1<<53-1) + 1, Stale: []bool{false}}, ftlleadintent.ErrPriorWear},
		{"requires stale page", ftlleadintent.Record{Sequence: 1, SuccessorGeneration: 2, Stale: []bool{false}}, ftlleadintent.ErrNoStalePages},
		{"empty width", ftlleadintent.Record{Sequence: 1, SuccessorGeneration: 2}, ftlleadintent.ErrPageCount},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			got, err := ftlleadintent.Encode(test.record)
			if err != test.want || got != ([ftlleadintent.FrameSize]byte{}) {
				t.Fatalf("Encode=%x/%v want zero/%v", got, err, test.want)
			}
		})
	}
}

func TestDecodeRefusalOrderAndZeroRecord(t *testing.T) {
	valid := mustEncode(t, ftlleadintent.Record{Bank: 1, Block: 17, Sequence: 4, SuccessorGeneration: 5, PriorCompletedErases: 6, Stale: []bool{true, false, true}})
	cases := []struct {
		name   string
		mutate func([]byte)
		want   error
	}{
		{"magic before version", func(b []byte) { b[0], b[4] = 'X', 2 }, ftlleadintent.ErrMagic},
		{"version before bank", func(b []byte) { b[4], b[5] = 2, 3 }, ftlleadintent.ErrVersion},
		{"bank before checksum", func(b []byte) { b[5], b[48] = 2, b[48]^1 }, ftlleadintent.ErrBank},
		{"checksum before block", func(b []byte) { b[6], b[48] = 255, b[48]^1 }, ftlleadintent.ErrChecksum},
		{"block before width", func(b []byte) { b[6], b[7] = 255, 0; reseal(b) }, ftlleadintent.ErrBlock},
		{"width before sequence", func(b []byte) { b[7] = 0; binary.LittleEndian.PutUint64(b[8:16], 0); reseal(b) }, ftlleadintent.ErrPageCount},
		{"sequence before generation", func(b []byte) {
			binary.LittleEndian.PutUint64(b[8:16], 0)
			binary.LittleEndian.PutUint64(b[16:24], 1)
			reseal(b)
		}, ftlleadintent.ErrSequence},
		{"generation before wear", func(b []byte) {
			binary.LittleEndian.PutUint64(b[16:24], 1)
			binary.LittleEndian.PutUint64(b[24:32], uint64(1<<53-1)+1)
			reseal(b)
		}, ftlleadintent.ErrSuccessorGeneration},
		{"wear before mask", func(b []byte) {
			binary.LittleEndian.PutUint64(b[24:32], uint64(1<<53-1)+1)
			b[32] |= 0x80
			reseal(b)
		}, ftlleadintent.ErrPriorWear},
		{"unused bit in partially used byte", func(b []byte) { b[32] |= 0x80; reseal(b) }, ftlleadintent.ErrUnusedBits},
		{"unused whole mask byte before empty mask", func(b []byte) { b[32], b[33] = 0, 0x80; reseal(b) }, ftlleadintent.ErrUnusedBits},
		{"requires stale bit", func(b []byte) { clearMask(b); reseal(b) }, ftlleadintent.ErrNoStalePages},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			bad := append([]byte(nil), valid[:]...)
			test.mutate(bad)
			assertDecodeError(t, bad, test.want)
		})
	}
	for length := 0; length < ftlleadintent.FrameSize; length++ {
		assertDecodeError(t, valid[:length], ftlleadintent.ErrLength)
	}
	assertDecodeError(t, append(append([]byte(nil), valid[:]...), 0), ftlleadintent.ErrLength)
}

func TestDecodeRejectsEmptyStaleMask(t *testing.T) {
	frame := mustEncode(t, ftlleadintent.Record{Bank: 0, Block: 0, Sequence: 1, SuccessorGeneration: 2, Stale: []bool{true}})
	clearMask(frame[:])
	reseal(frame[:])
	got, err := ftlleadintent.Decode(frame[:])
	if err != ftlleadintent.ErrNoStalePages || !reflect.DeepEqual(got, ftlleadintent.Record{}) {
		t.Fatalf("empty stale mask marker: got=%+v err=%v, want zero/ErrNoStalePages", got, err)
	}
}

func TestChecksumMismatchMarker(t *testing.T) {
	frame := mustEncode(t, ftlleadintent.Record{Bank: 0, Block: 0, Sequence: 1, SuccessorGeneration: 2, Stale: []bool{true}})
	frame[24] ^= 1
	got, err := ftlleadintent.Decode(frame[:])
	if err != ftlleadintent.ErrChecksum || !reflect.DeepEqual(got, ftlleadintent.Record{}) {
		t.Fatalf("checksum mismatch marker: got=%+v err=%v, want zero/ErrChecksum", got, err)
	}
}

func TestEveryBitFlipAndBoundaryWidth(t *testing.T) {
	record := ftlleadintent.Record{Bank: 1, Block: 127, Sequence: math.MaxUint64, SuccessorGeneration: math.MaxUint64, PriorCompletedErases: uint64(1<<53 - 1), Stale: maskAt(128, 0, 7, 8, 63, 127)}
	valid := mustEncode(t, record)
	for index := range valid {
		for bit := uint(0); bit < 8; bit++ {
			bad := append([]byte(nil), valid[:]...)
			bad[index] ^= 1 << bit
			want, wantErr := modelDecode(bad)
			got, gotErr := ftlleadintent.Decode(bad)
			if gotErr != wantErr || !reflect.DeepEqual(got, want) {
				t.Fatalf("byte=%d bit=%d got=%+v/%v model=%+v/%v", index, bit, got, gotErr, want, wantErr)
			}
		}
	}
	for _, width := range []int{1, 7, 8, 9, 127, 128} {
		stale := make([]bool, width)
		stale[width-1] = true
		input := ftlleadintent.Record{Bank: 1, Block: 127, Sequence: math.MaxUint64, SuccessorGeneration: math.MaxUint64, PriorCompletedErases: uint64(1<<53 - 1), Stale: stale}
		frame := mustEncode(t, input)
		decoded, err := ftlleadintent.Decode(frame[:])
		if err != nil || !reflect.DeepEqual(decoded, input) {
			t.Fatalf("width=%d boundary round trip=%+v/%v", width, decoded, err)
		}
	}
}

func TestDecodeOwnsMask(t *testing.T) {
	frame := mustEncode(t, ftlleadintent.Record{Bank: 1, Block: 12, Sequence: 5, SuccessorGeneration: 6, Stale: []bool{true, false, true, false, true, false, true, false, true}})
	before := append([]byte(nil), frame[:]...)
	got, err := ftlleadintent.Decode(frame[:])
	if err != nil {
		t.Fatal(err)
	}
	for i := range frame {
		frame[i] = 0
	}
	if !reflect.DeepEqual(got.Stale, []bool{true, false, true, false, true, false, true, false, true}) {
		t.Fatalf("decoded mask aliased input: %v", got.Stale)
	}
	reencoded, err := ftlleadintent.Encode(got)
	if err != nil || !bytes.Equal(reencoded[:], before) {
		t.Fatalf("owned value re-encode=%x/%v want %x", reencoded, err, before)
	}
}

func TestSeededRoundTrips(t *testing.T) {
	random := rand.New(rand.NewSource(0x236c1))
	for trial := 0; trial < 2000; trial++ {
		width := 1 + random.Intn(128)
		stale := make([]bool, width)
		for page := range stale {
			stale[page] = random.Intn(2) != 0
		}
		if !anyTrue(stale) {
			stale[random.Intn(width)] = true
		}
		record := ftlleadintent.Record{Bank: uint8(random.Intn(2)), Block: int64(random.Intn(128)), Sequence: random.Uint64(), SuccessorGeneration: 2 + random.Uint64()%(math.MaxUint64-1), PriorCompletedErases: random.Uint64() % (uint64(1<<53-1) + 1), Stale: stale}
		if record.Sequence == 0 {
			record.Sequence = math.MaxUint64
		}
		frame, err := ftlleadintent.Encode(record)
		if err != nil {
			t.Fatalf("trial=%d Encode: %v", trial, err)
		}
		got, err := ftlleadintent.Decode(frame[:])
		if err != nil || !reflect.DeepEqual(got, record) {
			t.Fatalf("trial=%d Decode=%+v/%v want %+v", trial, got, err, record)
		}
	}
}

func FuzzDecodeRaw(f *testing.F) {
	for _, record := range []ftlleadintent.Record{
		{Bank: 0, Block: 0, Sequence: 1, SuccessorGeneration: 2, Stale: []bool{true}},
		{Bank: 1, Block: 127, Sequence: math.MaxUint64, SuccessorGeneration: math.MaxUint64, PriorCompletedErases: uint64(1<<53 - 1), Stale: maskAt(128, 0, 127)},
		{Bank: 1, Block: 5, Sequence: 0x0102030405060708, SuccessorGeneration: 0x1122334455667788, PriorCompletedErases: 0x01020304050607, Stale: []bool{true, false, false, false, false, false, false, true, true}},
	} {
		frame, err := ftlleadintent.Encode(record)
		if err != nil {
			f.Fatal(err)
		}
		f.Add(frame[:])
	}
	valid := mustEncode(f, ftlleadintent.Record{Bank: 0, Block: 3, Sequence: 2, SuccessorGeneration: 3, Stale: []bool{true, false, true}})
	for _, mutate := range []func([]byte){
		func(b []byte) { b[0] ^= 1 },
		func(b []byte) { b[4] = 2 },
		func(b []byte) { b[5] = 2 },
		func(b []byte) { b[51] ^= 1 },
		func(b []byte) { b[6] = 128; reseal(b) },
		func(b []byte) { b[7] = 0; reseal(b) },
		func(b []byte) { binary.LittleEndian.PutUint64(b[8:16], 0); reseal(b) },
		func(b []byte) { binary.LittleEndian.PutUint64(b[16:24], 1); reseal(b) },
		func(b []byte) {
			binary.LittleEndian.PutUint64(b[24:32], uint64(1<<53-1)+1)
			reseal(b)
		},
		func(b []byte) { b[33] |= 0x80; reseal(b) },
		func(b []byte) { clearMask(b); reseal(b) },
	} {
		seed := append([]byte(nil), valid[:]...)
		mutate(seed)
		f.Add(seed)
	}
	f.Add([]byte{})
	f.Add([]byte("FTLR"))
	f.Add(make([]byte, ftlleadintent.FrameSize))
	f.Fuzz(func(t *testing.T, data []byte) {
		want, wantErr := modelDecode(data)
		got, gotErr := ftlleadintent.Decode(data)
		if gotErr != wantErr || !reflect.DeepEqual(got, want) {
			t.Fatalf("Decode=%+v/%v model=%+v/%v bytes=%x", got, gotErr, want, wantErr, data)
		}
		if gotErr == nil {
			frame, err := ftlleadintent.Encode(got)
			if err != nil || !bytes.Equal(frame[:], data) {
				t.Fatalf("canonical round trip=%x/%v input=%x", frame, err, data)
			}
		}
	})
}

func assertDecodeError(t *testing.T, frame []byte, want error) {
	t.Helper()
	got, err := ftlleadintent.Decode(frame)
	if err != want || !reflect.DeepEqual(got, ftlleadintent.Record{}) {
		t.Fatalf("Decode(%x)=%+v/%v want zero/%v", frame, got, err, want)
	}
}

func mustEncode(t testing.TB, record ftlleadintent.Record) [ftlleadintent.FrameSize]byte {
	t.Helper()
	frame, err := ftlleadintent.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func boolMask(width, bits int) []bool {
	result := make([]bool, width)
	for bit := range result {
		result[bit] = bits&(1<<bit) != 0
	}
	return result
}

func maskAt(width int, positions ...int) []bool {
	result := make([]bool, width)
	for _, position := range positions {
		result[position] = true
	}
	return result
}

func anyTrue(values []bool) bool {
	for _, value := range values {
		if value {
			return true
		}
	}
	return false
}

func clearMask(frame []byte) {
	for index := 32; index < 48; index++ {
		frame[index] = 0
	}
}

func reseal(frame []byte) { binary.LittleEndian.PutUint32(frame[48:52], bitwiseCRC32C(frame[:48])) }

func modelEncode(record ftlleadintent.Record) [ftlleadintent.FrameSize]byte {
	var frame [ftlleadintent.FrameSize]byte
	copy(frame[:4], []byte{'F', 'T', 'L', 'R'})
	frame[4], frame[5], frame[6], frame[7] = 1, record.Bank, byte(record.Block), byte(len(record.Stale))
	binary.LittleEndian.PutUint64(frame[8:16], record.Sequence)
	binary.LittleEndian.PutUint64(frame[16:24], record.SuccessorGeneration)
	binary.LittleEndian.PutUint64(frame[24:32], record.PriorCompletedErases)
	for page, stale := range record.Stale {
		if stale {
			frame[32+page/8] |= 1 << uint(page%8)
		}
	}
	binary.LittleEndian.PutUint32(frame[48:52], bitwiseCRC32C(frame[:48]))
	return frame
}

func modelDecode(frame []byte) (ftlleadintent.Record, error) {
	if len(frame) != ftlleadintent.FrameSize {
		return ftlleadintent.Record{}, ftlleadintent.ErrLength
	}
	if string(frame[:4]) != "FTLR" {
		return ftlleadintent.Record{}, ftlleadintent.ErrMagic
	}
	if frame[4] != 1 {
		return ftlleadintent.Record{}, ftlleadintent.ErrVersion
	}
	if frame[5] > 1 {
		return ftlleadintent.Record{}, ftlleadintent.ErrBank
	}
	if binary.LittleEndian.Uint32(frame[48:]) != bitwiseCRC32C(frame[:48]) {
		return ftlleadintent.Record{}, ftlleadintent.ErrChecksum
	}
	if frame[6] > 127 {
		return ftlleadintent.Record{}, ftlleadintent.ErrBlock
	}
	width := int(frame[7])
	if width < 1 || width > 128 {
		return ftlleadintent.Record{}, ftlleadintent.ErrPageCount
	}
	sequence := binary.LittleEndian.Uint64(frame[8:16])
	if sequence == 0 {
		return ftlleadintent.Record{}, ftlleadintent.ErrSequence
	}
	generation := binary.LittleEndian.Uint64(frame[16:24])
	if generation < 2 {
		return ftlleadintent.Record{}, ftlleadintent.ErrSuccessorGeneration
	}
	wear := binary.LittleEndian.Uint64(frame[24:32])
	if wear > uint64(1<<53-1) {
		return ftlleadintent.Record{}, ftlleadintent.ErrPriorWear
	}
	mask := frame[32:48]
	used := (width + 7) / 8
	if width%8 != 0 && mask[used-1]&byte(0xff<<uint(width%8)) != 0 {
		return ftlleadintent.Record{}, ftlleadintent.ErrUnusedBits
	}
	for _, value := range mask[used:] {
		if value != 0 {
			return ftlleadintent.Record{}, ftlleadintent.ErrUnusedBits
		}
	}
	stale := make([]bool, width)
	for page := range stale {
		stale[page] = mask[page/8]&(1<<uint(page%8)) != 0
	}
	if !anyTrue(stale) {
		return ftlleadintent.Record{}, ftlleadintent.ErrNoStalePages
	}
	return ftlleadintent.Record{Bank: frame[5], Block: int64(frame[6]), Sequence: sequence, SuccessorGeneration: generation, PriorCompletedErases: wear, Stale: stale}, nil
}

func bitwiseCRC32C(data []byte) uint32 {
	crc := uint32(0xffffffff)
	for _, value := range data {
		crc ^= uint32(value)
		for bit := 0; bit < 8; bit++ {
			if crc&1 != 0 {
				crc = (crc >> 1) ^ 0x82f63b78
			} else {
				crc >>= 1
			}
		}
	}
	return ^crc
}
