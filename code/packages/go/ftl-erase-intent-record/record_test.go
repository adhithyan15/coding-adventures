package ftleraseintentrecord_test

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"hash/crc32"
	"math"
	"math/rand"
	"testing"

	ftleraseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
)

const ninePageHex = "46544c450101090008070605040302010300000000000000070605040302010081010000000000000000000000000000f9c9db33"
const fullPageHex = "46544c4501018000ffffffffffffffff0000000000000000ffffffffffff1f0001010000000000000000000000000080dfcc494a"

func TestReferenceFramesAndBitOrder(t *testing.T) {
	if got := bitwiseCRC32C([]byte("123456789")); got != 0xe3069283 {
		t.Fatalf("independent CRC-32C check string = %08x, want e3069283", got)
	}
	cases := []struct {
		name   string
		intent ftleraseroleevidence.RetainedIntent
		golden string
	}{
		{
			name: "nine-page cross-byte mask",
			intent: ftleraseroleevidence.RetainedIntent{
				Sequence: 0x0102030405060708, Block: 3, CompletedErases: 0x0001020304050607,
				Stale: []bool{true, false, false, false, false, false, false, true, true},
			},
			golden: ninePageHex,
		},
		{
			name: "maximum geometry and scalar fields",
			intent: ftleraseroleevidence.RetainedIntent{
				Sequence: math.MaxUint64, Block: 0, CompletedErases: ftleraseintentrecord.MaxCompletedErases,
				Stale: maskAt(128, 0, 8, 127),
			},
			golden: fullPageHex,
		},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			want, err := hex.DecodeString(test.golden)
			if err != nil || len(want) != ftleraseintentrecord.FrameSize {
				t.Fatalf("bad pinned vector: %v", err)
			}
			frame, err := ftleraseintentrecord.Encode(test.intent)
			if test.name == "nine-page cross-byte mask" && (frame[32] != 0x81 || frame[33] != 0x01) {
				t.Fatalf("page 7/8 bit order frame mask bytes=%02x %02x, want 81 01", frame[32], frame[33])
			}
			if err != nil || !bytes.Equal(frame[:], want) {
				t.Fatalf("Encode=%x/%v, want %x", frame, err, want)
			}
			if modeled := modelFrame(test.intent); !bytes.Equal(frame[:], modeled[:]) {
				t.Fatalf("model frame=%x, runtime frame=%x", modeled, frame)
			}
			if gotCRC := binary.LittleEndian.Uint32(frame[48:52]); gotCRC != bitwiseCRC32C(frame[:48]) {
				t.Fatalf("independent bitwise CRC32C=%08x, frame checksum=%08x", bitwiseCRC32C(frame[:48]), gotCRC)
			}
			got, err := ftleraseintentrecord.Decode(want)
			if err != nil || !sameIntent(got, test.intent) {
				t.Fatalf("Decode=%+v/%v, want %+v", got, err, test.intent)
			}
			reencoded, err := ftleraseintentrecord.Encode(got)
			if err != nil || !bytes.Equal(reencoded[:], want) {
				t.Fatalf("canonical re-encode=%x/%v, want %x", reencoded, err, want)
			}
		})
	}
}

func TestEverySmallMaskRoundTrips(t *testing.T) {
	checked := 0
	for width := 1; width <= 8; width++ {
		for mask := 1; mask < 1<<width; mask++ {
			intent := ftleraseroleevidence.RetainedIntent{
				Sequence: uint64(mask), Block: int64(width), CompletedErases: uint64(width - 1),
				Stale: boolMask(width, mask),
			}
			frame, err := ftleraseintentrecord.Encode(intent)
			if err != nil {
				t.Fatalf("width=%d mask=%x encode: %v", width, mask, err)
			}
			modeled := modelFrame(intent)
			if !bytes.Equal(frame[:], modeled[:]) {
				t.Fatalf("width=%d mask=%x model frame=%x runtime frame=%x", width, mask, modeled, frame)
			}
			got, err := ftleraseintentrecord.Decode(frame[:])
			if err != nil || !sameIntent(got, intent) {
				t.Fatalf("width=%d mask=%x decode=%+v/%v", width, mask, got, err)
			}
			checked++
		}
	}
	if checked != 502 {
		t.Fatalf("checked %d small nonempty masks, want 502", checked)
	}
}

func TestEncodeValidationOrderReturnsZeroFrame(t *testing.T) {
	tooMany := make([]bool, 129)
	cases := []struct {
		name   string
		intent ftleraseroleevidence.RetainedIntent
		want   error
	}{
		{"sequence before all", ftleraseroleevidence.RetainedIntent{Block: -1, CompletedErases: ftleraseintentrecord.MaxCompletedErases + 1}, ftleraseintentrecord.ErrSequence},
		{"block before generation", ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: -1, CompletedErases: ftleraseintentrecord.MaxCompletedErases + 1}, ftleraseintentrecord.ErrBlock},
		{"generation before width", ftleraseroleevidence.RetainedIntent{Sequence: 1, CompletedErases: ftleraseintentrecord.MaxCompletedErases + 1, Stale: tooMany}, ftleraseintentrecord.ErrGeneration},
		{"width before stale", ftleraseroleevidence.RetainedIntent{Sequence: 1, Stale: tooMany}, ftleraseintentrecord.ErrPageCount},
		{"empty width", ftleraseroleevidence.RetainedIntent{Sequence: 1}, ftleraseintentrecord.ErrPageCount},
		{"requires a stale page", ftleraseroleevidence.RetainedIntent{Sequence: 1, Stale: make([]bool, 1)}, ftleraseintentrecord.ErrNoStalePages},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			got, err := ftleraseintentrecord.Encode(test.intent)
			if !errors.Is(err, test.want) || got != ([ftleraseintentrecord.FrameSize]byte{}) {
				t.Fatalf("Encode=%x/%v, want zero/%v", got, err, test.want)
			}
		})
	}
}

func TestDecodeFramingAndChecksumPrecedence(t *testing.T) {
	frame := decodeGolden(t, ninePageHex)
	cases := []struct {
		name   string
		mutate func([]byte)
		want   error
	}{
		{"magic before version", func(b []byte) { b[0], b[4] = 'X', 2 }, ftleraseintentrecord.ErrMagic},
		{"version before kind", func(b []byte) { b[4], b[5] = 2, 0 }, ftleraseintentrecord.ErrVersion},
		{"kind before checksum", func(b []byte) { b[5] = 2 }, ftleraseintentrecord.ErrKind},
		{"checksum before scalar fields", func(b []byte) { binary.LittleEndian.PutUint64(b[8:16], 0) }, ftleraseintentrecord.ErrChecksum},
		{"checksum byte corruption", func(b []byte) { b[51] ^= 1 }, ftleraseintentrecord.ErrChecksum},
	}
	badBody := append([]byte(nil), frame...)
	badBody[32] ^= 1
	if got, err := ftleraseintentrecord.Decode(badBody); !errors.Is(err, ftleraseintentrecord.ErrChecksum) || !sameIntent(got, ftleraseroleevidence.RetainedIntent{}) {
		t.Fatalf("checksum mismatch must precede payload: got=%+v err=%v", got, err)
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			bad := append([]byte(nil), frame...)
			test.mutate(bad)
			assertDecodeError(t, bad, test.want)
		})
	}
	for length := 0; length < ftleraseintentrecord.FrameSize; length++ {
		assertDecodeError(t, frame[:length], ftleraseintentrecord.ErrLength)
	}
	assertDecodeError(t, append(append([]byte(nil), frame...), 0), ftleraseintentrecord.ErrLength)
}

func TestUnusedMaskBitsMustBeRefused(t *testing.T) {
	bad := decodeGolden(t, ninePageHex)
	bad[33] |= 0x80
	putChecksum(bad)
	if got, err := ftleraseintentrecord.Decode(bad); !errors.Is(err, ftleraseintentrecord.ErrUnusedBits) || !sameIntent(got, ftleraseroleevidence.RetainedIntent{}) {
		t.Fatalf("unused mask bits must be refused: got=%+v err=%v", got, err)
	}
}

func TestDecodeFieldValidationOrder(t *testing.T) {
	base := decodeGolden(t, ninePageHex)
	cases := []struct {
		name   string
		mutate func([]byte)
		want   error
	}{
		{"sequence before block", func(b []byte) {
			binary.LittleEndian.PutUint64(b[8:16], 0)
			binary.LittleEndian.PutUint64(b[16:24], math.MaxUint64)
		}, ftleraseintentrecord.ErrSequence},
		{"block before generation", func(b []byte) {
			binary.LittleEndian.PutUint64(b[16:24], math.MaxUint64)
			binary.LittleEndian.PutUint64(b[24:32], ftleraseintentrecord.MaxCompletedErases+1)
		}, ftleraseintentrecord.ErrBlock},
		{"generation before page count", func(b []byte) {
			binary.LittleEndian.PutUint64(b[24:32], ftleraseintentrecord.MaxCompletedErases+1)
			binary.LittleEndian.PutUint16(b[6:8], 0)
		}, ftleraseintentrecord.ErrGeneration},
		{"page count before unused bits", func(b []byte) { binary.LittleEndian.PutUint16(b[6:8], 0); b[33] = 0xff }, ftleraseintentrecord.ErrPageCount},
		{"page count above maximum", func(b []byte) { binary.LittleEndian.PutUint16(b[6:8], 129) }, ftleraseintentrecord.ErrPageCount},
		{"unused tail bits", func(b []byte) { b[33] |= 0x80 }, ftleraseintentrecord.ErrUnusedBits},
		{"unused later mask byte", func(b []byte) { b[34] = 1 }, ftleraseintentrecord.ErrUnusedBits},
		{"no stale pages", func(b []byte) { clear(b[32:48]) }, ftleraseintentrecord.ErrNoStalePages},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			bad := append([]byte(nil), base...)
			test.mutate(bad)
			putChecksum(bad)
			assertDecodeError(t, bad, test.want)
		})
	}
}

func TestDecodeOwnsMaskAndRejectsAllFrameBitFlips(t *testing.T) {
	frame := decodeGolden(t, ninePageHex)
	intent, err := ftleraseintentrecord.Decode(frame)
	if err != nil {
		t.Fatal(err)
	}
	before := append([]byte(nil), frame...)
	clear(intent.Stale)
	if !bytes.Equal(before, frame) {
		t.Fatal("decoded stale mask aliases frame bytes")
	}
	for bit := 0; bit < ftleraseintentrecord.FrameSize*8; bit++ {
		bad := append([]byte(nil), before...)
		bad[bit/8] ^= 1 << uint(bit%8)
		want := ftleraseintentrecord.ErrChecksum
		switch bit / 8 {
		case 0, 1, 2, 3:
			want = ftleraseintentrecord.ErrMagic
		case 4:
			want = ftleraseintentrecord.ErrVersion
		case 5:
			want = ftleraseintentrecord.ErrKind
		}
		assertDecodeError(t, bad, want)
	}
}

func TestPortableFieldBoundaries(t *testing.T) {
	for _, width := range []int{1, 7, 8, 9, 127, 128} {
		stale := make([]bool, width)
		stale[0] = true
		if width == 128 {
			stale[127] = true
		}
		intent := ftleraseroleevidence.RetainedIntent{Sequence: math.MaxUint64, Block: math.MaxInt64, CompletedErases: ftleraseintentrecord.MaxCompletedErases, Stale: stale}
		frame, err := ftleraseintentrecord.Encode(intent)
		if err != nil {
			t.Fatalf("width %d: %v", width, err)
		}
		got, err := ftleraseintentrecord.Decode(frame[:])
		if err != nil || !sameIntent(got, intent) {
			t.Fatalf("width %d boundary roundtrip=%+v/%v", width, got, err)
		}
	}
	if _, err := ftleraseintentrecord.Encode(ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: math.MaxInt64, Stale: []bool{true}}); err != nil {
		t.Fatalf("maximum signed block rejected: %v", err)
	}
}

func TestSeededRoundTrip(t *testing.T) {
	const seed int64 = 0xDB05E3B3F
	random := rand.New(rand.NewSource(seed))
	for index := 0; index < 12000; index++ {
		width := 1 + random.Intn(ftleraseintentrecord.MaxPageCount)
		stale := make([]bool, width)
		set := false
		for page := range stale {
			stale[page] = random.Intn(5) == 0
			set = set || stale[page]
		}
		if !set {
			stale[random.Intn(width)] = true
		}
		intent := ftleraseroleevidence.RetainedIntent{
			Sequence: random.Uint64(), Block: random.Int63(),
			CompletedErases: random.Uint64() % (ftleraseintentrecord.MaxCompletedErases + 1), Stale: stale,
		}
		if intent.Sequence == 0 {
			intent.Sequence = 1
		}
		frame, err := ftleraseintentrecord.Encode(intent)
		if err != nil {
			t.Fatalf("seed=0x%x record=%d encode: %v", seed, index, err)
		}
		modeled := modelFrame(intent)
		if !bytes.Equal(frame[:], modeled[:]) {
			t.Fatalf("seed=0x%x record=%d model frame=%x runtime frame=%x", seed, index, modeled, frame)
		}
		got, err := ftleraseintentrecord.Decode(frame[:])
		if err != nil || !sameIntent(got, intent) {
			t.Fatalf("seed=0x%x record=%d got=%+v/%v want=%+v", seed, index, got, err, intent)
		}
	}
}

func FuzzDecodeRaw(f *testing.F) {
	for _, text := range []string{ninePageHex, fullPageHex} {
		frame, err := hex.DecodeString(text)
		if err != nil {
			f.Fatal(err)
		}
		f.Add(frame)
		f.Add(frame[:17])
		corrupt := append([]byte(nil), frame...)
		corrupt[32] ^= 1
		f.Add(corrupt)
	}
	f.Add([]byte("FTLE"))
	f.Fuzz(func(t *testing.T, input []byte) {
		got, err := ftleraseintentrecord.Decode(input)
		if err != nil {
			if !sameIntent(got, ftleraseroleevidence.RetainedIntent{}) {
				t.Fatalf("refusal returned nonzero intent: %+v/%v", got, err)
			}
			return
		}
		encoded, err := ftleraseintentrecord.Encode(got)
		if err != nil || !bytes.Equal(encoded[:], input) {
			t.Fatalf("accepted frame not canonical: %+v, encoded=%x, err=%v", got, encoded, err)
		}
	})
}

func FuzzRoundTripIntent(f *testing.F) {
	f.Add([]byte{1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1})
	f.Add([]byte{0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 127, 0, 0, 0, 0xff})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) < 13 {
			return
		}
		sequence := binary.LittleEndian.Uint64(input[0:8])
		block := int64(int8(input[8]))
		generation := uint64(binary.LittleEndian.Uint16(input[9:11]))
		width := int(input[11] % (ftleraseintentrecord.MaxPageCount + 1))
		intent := ftleraseroleevidence.RetainedIntent{Sequence: sequence, Block: block, CompletedErases: generation, Stale: make([]bool, width)}
		for page := range intent.Stale {
			intent.Stale[page] = input[12+page%(len(input)-12)]&(1<<uint(page%8)) != 0
		}
		frame, err := ftleraseintentrecord.Encode(intent)
		if err != nil {
			if frame != ([ftleraseintentrecord.FrameSize]byte{}) {
				t.Fatalf("encode refusal returned nonzero frame: %x/%v", frame, err)
			}
			return
		}
		modeled := modelFrame(intent)
		if frame != modeled {
			t.Fatalf("fuzz frame differs from independent model: %x vs %x", frame, modeled)
		}
		got, err := ftleraseintentrecord.Decode(frame[:])
		if err != nil || !sameIntent(got, intent) {
			t.Fatalf("roundtrip got=%+v/%v want=%+v", got, err, intent)
		}
	})
}

func modelFrame(intent ftleraseroleevidence.RetainedIntent) [52]byte {
	var frame [52]byte
	copy(frame[:4], []byte{'F', 'T', 'L', 'E'})
	frame[4], frame[5] = 1, 1
	modelPutLE16(frame[6:8], uint16(len(intent.Stale)))
	modelPutLE64(frame[8:16], intent.Sequence)
	modelPutLE64(frame[16:24], uint64(intent.Block))
	modelPutLE64(frame[24:32], intent.CompletedErases)
	for page, stale := range intent.Stale {
		if stale {
			frame[32+page/8] |= 1 << uint(page%8)
		}
	}
	modelPutLE32(frame[48:52], bitwiseCRC32C(frame[:48]))
	return frame
}

func modelPutLE16(destination []byte, value uint16) {
	for index := range destination {
		destination[index] = byte(value >> uint(8*index))
	}
}

func modelPutLE32(destination []byte, value uint32) {
	for index := range destination {
		destination[index] = byte(value >> uint(8*index))
	}
}

func modelPutLE64(destination []byte, value uint64) {
	for index := range destination {
		destination[index] = byte(value >> uint(8*index))
	}
}

func bitwiseCRC32C(input []byte) uint32 {
	crc := uint32(0xffffffff)
	for _, octet := range input {
		crc ^= uint32(octet)
		for bit := 0; bit < 8; bit++ {
			mask := uint32(0) - (crc & 1)
			crc = (crc >> 1) ^ (0x82f63b78 & mask)
		}
	}
	return ^crc
}

func decodeGolden(t *testing.T, text string) []byte {
	t.Helper()
	frame, err := hex.DecodeString(text)
	if err != nil || len(frame) != ftleraseintentrecord.FrameSize {
		t.Fatalf("invalid golden vector: %v", err)
	}
	return frame
}

func putChecksum(frame []byte) {
	binary.LittleEndian.PutUint32(frame[48:52], crc32.Checksum(frame[:48], crc32.MakeTable(crc32.Castagnoli)))
}

func assertDecodeError(t *testing.T, frame []byte, want error) {
	t.Helper()
	got, err := ftleraseintentrecord.Decode(frame)
	if !errors.Is(err, want) || !sameIntent(got, ftleraseroleevidence.RetainedIntent{}) {
		t.Fatalf("Decode intent=%+v err=%v; want zero/%v", got, err, want)
	}
}

func sameIntent(left, right ftleraseroleevidence.RetainedIntent) bool {
	if left.Sequence != right.Sequence || left.Block != right.Block || left.CompletedErases != right.CompletedErases || len(left.Stale) != len(right.Stale) || (left.Stale == nil) != (right.Stale == nil) {
		return false
	}
	for page := range left.Stale {
		if left.Stale[page] != right.Stale[page] {
			return false
		}
	}
	return true
}

func boolMask(width, mask int) []bool {
	result := make([]bool, width)
	for page := range result {
		result[page] = mask&(1<<page) != 0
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
