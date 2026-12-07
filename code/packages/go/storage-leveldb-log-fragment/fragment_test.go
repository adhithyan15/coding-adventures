package storageleveldblogfragment

import (
	"bytes"
	"encoding/binary"
	"errors"
	"hash/crc32"
	"math/bits"
	"testing"
)

const testMaskDelta uint32 = 0xa282ead8

func TestPinnedLevelDBPhysicalVectors(t *testing.T) {
	vectors := []struct {
		typ     Type
		payload []byte
		wire    []byte
	}{
		{Full, nil, []byte{0x05, 0x2b, 0x28, 0x43, 0x00, 0x00, 0x01}},
		{Full, []byte("abc"), []byte{0xf2, 0x70, 0xe8, 0x9d, 0x03, 0x00, 0x01, 0x61, 0x62, 0x63}},
		{First, []byte("abc"), []byte{0x37, 0x2d, 0x9a, 0x8b, 0x03, 0x00, 0x02, 0x61, 0x62, 0x63}},
		{Middle, []byte{0x00, 0xff, 0x01}, []byte{0x72, 0xe2, 0x7f, 0x6d, 0x03, 0x00, 0x03, 0x00, 0xff, 0x01}},
		{Last, []byte("abc"), []byte{0xad, 0xb5, 0x75, 0x70, 0x03, 0x00, 0x04, 0x61, 0x62, 0x63}},
	}
	for _, vector := range vectors {
		got, err := Encode(0, vector.typ, vector.payload)
		if err != nil || !bytes.Equal(got, vector.wire) {
			t.Fatalf("Encode(%d,%x)=(%x,%v), want %x", vector.typ, vector.payload, got, err, vector.wire)
		}
		decoded, consumed, err := Decode(0, vector.wire)
		if err != nil || decoded.Type != vector.typ || !bytes.Equal(decoded.Payload, vector.payload) || consumed != len(vector.wire) {
			t.Fatalf("Decode(%x)=(%+v,%d,%v)", vector.wire, decoded, consumed, err)
		}
	}
}

func TestEncodeDecodeMatchStandardCastagnoliReference(t *testing.T) {
	for typ := Full; typ <= Last; typ++ {
		for length := 0; length <= MaxPayloadBytes; length += 509 {
			payload := bytes.Repeat([]byte{byte(typ*37 + Type(length%251))}, length)
			got, err := Encode(73, typ, payload)
			if err != nil {
				t.Fatal(err)
			}
			want := referenceFrame(typ, payload)
			if !bytes.Equal(got, want) {
				t.Fatalf("type %d len %d differs from standard Castagnoli reference", typ, length)
			}
			decoded, n, err := Decode(73, got)
			if err != nil || n != len(got) || decoded.Type != typ || !bytes.Equal(decoded.Payload, payload) {
				t.Fatalf("type %d len %d round trip=(%+v,%d,%v)", typ, length, decoded, n, err)
			}
		}
	}
	payload := bytes.Repeat([]byte{0xa5}, MaxPayloadBytes)
	encoded, err := Encode(0, Full, payload)
	if err != nil || len(encoded) != BlockBytes {
		t.Fatalf("maximum frame len=%d err=%v", len(encoded), err)
	}
	if want := referenceFrame(Full, payload); !bytes.Equal(encoded, want) {
		t.Fatal("maximum frame differs from independent reference")
	}
}

func TestEncodeBlockBoundaries(t *testing.T) {
	for _, offset := range []int64{-1, BlockBytes - HeaderBytes + 1, BlockBytes, 1 << 40, int64(^uint64(0) >> 1)} {
		if frame, err := Encode(offset, Full, nil); frame != nil || !errors.Is(err, ErrInvalidBoundary) {
			t.Errorf("Encode offset %d = (%x,%v), want boundary refusal", offset, frame, err)
		}
		if fragment, consumed, err := Decode(offset, nil); !isZeroFragment(fragment) || consumed != 0 || !errors.Is(err, ErrInvalidBoundary) {
			t.Errorf("Decode offset %d = (%+v,%d,%v), want zero boundary refusal", offset, fragment, consumed, err)
		}
	}
	for offset := int64(BlockBytes - HeaderBytes - 3); offset <= BlockBytes-HeaderBytes+1; offset++ {
		frame, err := Encode(offset, Full, []byte{1, 2, 3})
		if offset+HeaderBytes+3 <= BlockBytes {
			if err != nil || int64(len(frame))+offset > BlockBytes {
				t.Errorf("Encode offset %d refused fitting frame: %v", offset, err)
			}
		} else if frame != nil || !errors.Is(err, ErrInvalidBoundary) {
			t.Errorf("Encode offset %d = (%x,%v), want boundary refusal", offset, frame, err)
		}
	}
	lastHeader, err := Encode(BlockBytes-HeaderBytes, Last, nil)
	if err != nil || len(lastHeader) != HeaderBytes {
		t.Fatalf("seven-byte remainder Encode=(%x,%v)", lastHeader, err)
	}
	decoded, consumed, err := Decode(BlockBytes-HeaderBytes, lastHeader)
	if err != nil || consumed != HeaderBytes || decoded.Type != Last || decoded.Payload == nil || len(decoded.Payload) != 0 {
		t.Fatalf("seven-byte remainder Decode=(%+v,%d,%v)", decoded, consumed, err)
	}
	if frame, err := Encode(BlockBytes-HeaderBytes, Last, []byte{1}); frame != nil || !errors.Is(err, ErrInvalidBoundary) {
		t.Fatalf("one-byte overrun Encode=(%x,%v)", frame, err)
	}
}

func TestDecodeRefusalOrderAndZeroOutputs(t *testing.T) {
	for prefix := 0; prefix < HeaderBytes; prefix++ {
		fragment, consumed, err := Decode(0, make([]byte, prefix))
		if !isZeroFragment(fragment) || consumed != 0 || !errors.Is(err, ErrShortInput) {
			t.Errorf("short header prefix %d = (%+v,%d,%v)", prefix, fragment, consumed, err)
		}
	}
	valid, err := Encode(0, Full, []byte("abc"))
	if err != nil {
		t.Fatal(err)
	}
	for prefix := HeaderBytes; prefix < len(valid); prefix++ {
		fragment, consumed, err := Decode(0, valid[:prefix])
		if !isZeroFragment(fragment) || consumed != 0 || !errors.Is(err, ErrShortInput) {
			t.Errorf("short body prefix %d = (%+v,%d,%v)", prefix, fragment, consumed, err)
		}
	}
	crossingHeader := make([]byte, HeaderBytes)
	binary.LittleEndian.PutUint16(crossingHeader[4:6], 1)
	if fragment, consumed, err := Decode(BlockBytes-HeaderBytes, crossingHeader); !isZeroFragment(fragment) || consumed != 0 || !errors.Is(err, ErrInvalidBoundary) {
		t.Fatalf("cross-block declared length = (%+v,%d,%v)", fragment, consumed, err)
	}
	unknown := referenceFrame(Type(0), []byte("kind"))
	unknown[0] ^= 0xff // The invalid type precedes checksum validation.
	if fragment, consumed, err := Decode(0, unknown); !isZeroFragment(fragment) || consumed != 0 || !errors.Is(err, ErrInvalidType) {
		t.Fatalf("unknown type = (%+v,%d,%v)", fragment, consumed, err)
	}
	badChecksum := bytes.Clone(valid)
	badChecksum[0] ^= 1
	if fragment, consumed, err := Decode(0, badChecksum); !isZeroFragment(fragment) || consumed != 0 || !errors.Is(err, ErrChecksumMismatch) {
		t.Fatalf("bad checksum = (%+v,%d,%v)", fragment, consumed, err)
	}
	if frame, err := Encode(-1, Type(0), nil); frame != nil || !errors.Is(err, ErrInvalidBoundary) {
		t.Fatalf("Encode boundary/type precedence = (%x,%v)", frame, err)
	}
	if frame, err := Encode(0, Type(0), nil); frame != nil || !errors.Is(err, ErrInvalidType) {
		t.Fatalf("Encode invalid type = (%x,%v)", frame, err)
	}
}

func TestDecodeConsumesOneAndDetachesPayload(t *testing.T) {
	first, err := Encode(99, First, []byte("part one"))
	if err != nil {
		t.Fatal(err)
	}
	nextOffset := int64(99 + len(first))
	second, err := Encode(nextOffset, Last, []byte("part two"))
	if err != nil {
		t.Fatal(err)
	}
	stream := append(bytes.Clone(first), second...)
	decoded, consumed, err := Decode(99, stream)
	if err != nil || consumed != len(first) || decoded.Type != First || !bytes.Equal(decoded.Payload, []byte("part one")) {
		t.Fatalf("first Decode=(%+v,%d,%v), want consumed=%d", decoded, consumed, err, len(first))
	}
	decoded.Payload[0] ^= 0xff
	if stream[HeaderBytes] == decoded.Payload[0] {
		t.Fatal("mutating decoded payload changed available bytes")
	}
	next, nextConsumed, err := Decode(nextOffset, stream[consumed:])
	if err != nil || nextConsumed != len(second) || next.Type != Last || !bytes.Equal(next.Payload, []byte("part two")) {
		t.Fatalf("second Decode=(%+v,%d,%v)", next, nextConsumed, err)
	}
	if !bytes.Equal(stream[consumed:], second) {
		t.Fatal("decoding the first fragment mutated following bytes")
	}
}

func TestDecodeFrameAcceptsEveryRawTypeAndStrictDecodeKeepsOrder(t *testing.T) {
	for raw := 0; raw <= 255; raw++ {
		typ := Type(raw)
		payload := []byte{byte(raw), byte(raw >> 1), 0xff}
		offset := int64((raw * 127) % (BlockBytes - HeaderBytes + 1))
		frame := referenceFrame(typ, payload)
		stream := append(bytes.Clone(frame), []byte("following")...)
		got, consumed, err := DecodeFrame(offset, stream)
		if err != nil || consumed != len(frame) || got.Type != typ || !bytes.Equal(got.Payload, payload) {
			t.Fatalf("DecodeFrame type %d=(%+v,%d,%v), want payload %x width %d", raw, got, consumed, err, payload, len(frame))
		}
		if !bytes.Equal(stream[consumed:], []byte("following")) {
			t.Fatalf("DecodeFrame type %d changed following bytes", raw)
		}
		strict, strictConsumed, strictErr := Decode(offset, frame)
		if validType(typ) {
			if strictErr != nil || strictConsumed != consumed || strict.Type != typ || !bytes.Equal(strict.Payload, payload) {
				t.Fatalf("strict Decode type %d=(%+v,%d,%v)", raw, strict, strictConsumed, strictErr)
			}
		} else if !isZeroFragment(strict) || strictConsumed != 0 || strictErr != ErrInvalidType {
			t.Fatalf("strict Decode unknown type %d=(%+v,%d,%v)", raw, strict, strictConsumed, strictErr)
		}

		corrupt := bytes.Clone(frame)
		corrupt[0] ^= 1
		if got, n, err := DecodeFrame(offset, corrupt); !isZeroFragment(got) || n != 0 || err != ErrChecksumMismatch {
			t.Fatalf("raw bad checksum type %d=(%+v,%d,%v)", raw, got, n, err)
		}
		strict, n, strictErr := Decode(offset, corrupt)
		wantErr := ErrChecksumMismatch
		if !validType(typ) {
			wantErr = ErrInvalidType
		}
		if !isZeroFragment(strict) || n != 0 || strictErr != wantErr {
			t.Fatalf("strict bad checksum type %d=(%+v,%d,%v), want %v", raw, strict, n, strictErr, wantErr)
		}
	}
}

func TestDecodeFrameBoundsErrorsAndDetachedPayload(t *testing.T) {
	frame := referenceFrame(Type(255), []byte("detached raw"))
	for _, test := range []struct {
		name      string
		offset    int64
		available []byte
		want      error
	}{
		{"negative-offset", -1, nil, ErrInvalidBoundary},
		{"short-header", 0, make([]byte, HeaderBytes-1), ErrShortInput},
		{"short-payload", 0, frame[:len(frame)-1], ErrShortInput},
		{"declared-crosses-block", BlockBytes - HeaderBytes, func() []byte {
			data := make([]byte, HeaderBytes)
			binary.LittleEndian.PutUint16(data[4:6], 1)
			return data
		}(), ErrInvalidBoundary},
	} {
		t.Run(test.name, func(t *testing.T) {
			if fragment, consumed, err := DecodeFrame(test.offset, test.available); !isZeroFragment(fragment) || consumed != 0 || err != test.want {
				t.Fatalf("DecodeFrame=(%+v,%d,%v), want %v", fragment, consumed, err, test.want)
			}
		})
	}

	maximum, err := Encode(0, Full, bytes.Repeat([]byte{0x91}, MaxPayloadBytes))
	if err != nil {
		t.Fatal(err)
	}
	decoded, consumed, err := DecodeFrame(0, maximum)
	if err != nil || decoded.Type != Full || len(decoded.Payload) != MaxPayloadBytes || consumed != BlockBytes {
		t.Fatalf("maximum raw frame=(type %d,len %d,%d,%v)", decoded.Type, len(decoded.Payload), consumed, err)
	}

	input := referenceFrame(Type(0), []byte("owned"))
	decoded, _, err = DecodeFrame(0, input)
	if err != nil {
		t.Fatal(err)
	}
	input[HeaderBytes] ^= 0xff
	if !bytes.Equal(decoded.Payload, []byte("owned")) {
		t.Fatal("raw frame payload aliases input bytes")
	}
	inputByte := input[HeaderBytes]
	decoded.Payload[0] ^= 0xff
	if input[HeaderBytes] != inputByte {
		t.Fatal("mutating raw payload changed input")
	}
}

func TestDecodeFrameChecksUnknownRawChecksumBeforeStrictTypeError(t *testing.T) {
	frame := referenceFrame(Type(255), []byte("unknown raw type"))
	frame[0] ^= 0x80
	if fragment, consumed, err := DecodeFrame(0, frame); !isZeroFragment(fragment) || consumed != 0 || err != ErrChecksumMismatch {
		t.Fatalf("raw bad checksum=(%+v,%d,%v)", fragment, consumed, err)
	}
	if fragment, consumed, err := Decode(0, frame); !isZeroFragment(fragment) || consumed != 0 || err != ErrInvalidType {
		t.Fatalf("strict bad checksum=(%+v,%d,%v), want type refusal first", fragment, consumed, err)
	}
}

func FuzzFragmentRoundTrip(f *testing.F) {
	f.Add(int64(0), byte(Full), []byte("record"))
	f.Add(int64(BlockBytes-HeaderBytes), byte(Last), []byte{})
	f.Add(int64(-1), byte(First), []byte("bad offset"))
	f.Fuzz(func(t *testing.T, offset int64, rawType byte, payload []byte) {
		if len(payload) > BlockBytes {
			t.Skip()
		}
		typ := Type(rawType)
		frame, err := Encode(offset, typ, payload)
		if err != nil {
			if frame != nil {
				t.Fatalf("refusal returned frame %x", frame)
			}
			return
		}
		fragment, consumed, err := Decode(offset, frame)
		if err != nil || consumed != len(frame) || fragment.Type != typ || !bytes.Equal(fragment.Payload, payload) {
			t.Fatalf("round trip=(%+v,%d,%v)", fragment, consumed, err)
		}
	})
}

func FuzzFragmentDecode(f *testing.F) {
	f.Add(int64(0), referenceFrame(Full, []byte("wire")))
	f.Add(int64(BlockBytes-HeaderBytes), referenceFrame(Last, nil))
	f.Add(int64(-1), []byte{})
	f.Fuzz(func(t *testing.T, offset int64, available []byte) {
		if len(available) > BlockBytes*2 {
			t.Skip()
		}
		fragment, consumed, err := Decode(offset, available)
		if err != nil {
			if !isZeroFragment(fragment) || consumed != 0 {
				t.Fatalf("refusal leaked result=(%+v,%d): %v", fragment, consumed, err)
			}
			return
		}
		if consumed < HeaderBytes || consumed > len(available) || !validType(fragment.Type) || len(fragment.Payload)+HeaderBytes != consumed {
			t.Fatalf("invalid accepted result=(%+v,%d), available=%d", fragment, consumed, len(available))
		}
	})
}

func FuzzDecodeFrame(f *testing.F) {
	f.Add(int64(0), referenceFrame(Type(0), nil))
	f.Add(int64(1), referenceFrame(Type(255), []byte("raw")))
	f.Add(int64(BlockBytes-HeaderBytes), referenceFrame(Type(128), nil))
	f.Add(int64(-1), []byte{})
	f.Fuzz(func(t *testing.T, offset int64, available []byte) {
		if len(available) > BlockBytes*2 {
			t.Skip()
		}
		fragment, consumed, err := DecodeFrame(offset, available)
		if err != nil {
			if !isZeroFragment(fragment) || consumed != 0 {
				t.Fatalf("raw refusal leaked=(%+v,%d): %v", fragment, consumed, err)
			}
			return
		}
		if consumed < HeaderBytes || consumed > len(available) || HeaderBytes+len(fragment.Payload) != consumed {
			t.Fatalf("invalid raw result=(%+v,%d), available=%d", fragment, consumed, len(available))
		}
		if validType(fragment.Type) {
			if strict, width, err := Decode(offset, available); err != nil || width != consumed || strict.Type != fragment.Type || !bytes.Equal(strict.Payload, fragment.Payload) {
				t.Fatalf("strict typed frame=(%+v,%d,%v)", strict, width, err)
			}
		} else if strict, width, err := Decode(offset, available); !isZeroFragment(strict) || width != 0 || err != ErrInvalidType {
			t.Fatalf("strict unknown frame=(%+v,%d,%v)", strict, width, err)
		}
	})
}

func referenceFrame(typ Type, payload []byte) []byte {
	checksumInput := make([]byte, len(payload)+1)
	checksumInput[0] = byte(typ)
	copy(checksumInput[1:], payload)
	checksum := crc32.Checksum(checksumInput, crc32.MakeTable(crc32.Castagnoli))
	masked := bits.RotateLeft32(checksum, 17) + testMaskDelta
	frame := make([]byte, HeaderBytes+len(payload))
	binary.LittleEndian.PutUint32(frame[:4], masked)
	binary.LittleEndian.PutUint16(frame[4:6], uint16(len(payload)))
	frame[6] = byte(typ)
	copy(frame[HeaderBytes:], payload)
	return frame
}

func isZeroFragment(fragment Fragment) bool { return fragment.Type == 0 && fragment.Payload == nil }
