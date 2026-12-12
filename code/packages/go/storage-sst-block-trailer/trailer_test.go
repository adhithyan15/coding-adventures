package storagesstblocktrailer

import (
	"bytes"
	"encoding/binary"
	"errors"
	"hash/crc32"
	"math/bits"
	"testing"
)

func TestIndependentLevelDBGoldenVectors(t *testing.T) {
	tests := []struct {
		payload []byte
		wire    []byte
	}{
		{nil, []byte{0x00, 0xd2, 0x8f, 0x25, 0x49}},
		{[]byte("abc"), []byte{0x61, 0x62, 0x63, 0x00, 0x00, 0x54, 0x1b, 0xbf}},
		{[]byte{0x00, 0xff, 0x01}, []byte{0x00, 0xff, 0x01, 0x00, 0x59, 0x80, 0xb4, 0x92}},
	}
	for _, test := range tests {
		got, err := Encode(test.payload)
		if err != nil || !bytes.Equal(got, test.wire) {
			t.Fatalf("Encode(%x) = %x, %v, want %x", test.payload, got, err, test.wire)
		}
		decoded, err := Decode(test.wire)
		if err != nil || !bytes.Equal(decoded, test.payload) {
			t.Fatalf("Decode(%x) = %x, %v", test.wire, decoded, err)
		}
	}
}

func TestEncodeMatchesStandardCastagnoliReference(t *testing.T) {
	for seed := range 96 {
		payload := bytes.Repeat([]byte{byte(seed * 31)}, seed*137)
		got, err := Encode(payload)
		if err != nil {
			t.Fatal(err)
		}
		if want := referenceFrame(payload, CompressionTypeUncompressed); !bytes.Equal(got, want) {
			t.Fatalf("seed %d differs from Go Castagnoli reference", seed)
		}
	}
}

func TestShortInputSizeTypeAndChecksumErrors(t *testing.T) {
	for length := 0; length < trailerBytes; length++ {
		decoded, err := Decode(bytes.Repeat([]byte{0}, length))
		if !errors.Is(err, ErrShortInput) || decoded != nil {
			t.Errorf("Decode(%d short bytes) = %x, %v", length, decoded, err)
		}
	}
	if framed, err := Encode(bytes.Repeat([]byte{1}, MaxPayloadBytes+1)); !errors.Is(err, ErrPayloadTooLarge) || framed != nil {
		t.Fatalf("oversized Encode = %v, %v", framed, err)
	}
	oversized := make([]byte, MaxPayloadBytes+1+trailerBytes)
	oversized[MaxPayloadBytes+1] = 7
	if decoded, err := Decode(oversized); !errors.Is(err, ErrPayloadTooLarge) || decoded != nil {
		t.Fatalf("oversized Decode = %x, %v, want size error before type", decoded, err)
	}
	unsupported := referenceFrame([]byte("unsupported"), 7)
	if decoded, err := Decode(unsupported); !errors.Is(err, ErrUnsupportedType) || decoded != nil {
		t.Fatalf("unsupported type with correct checksum = %x, %v", decoded, err)
	}
	unsupported[len(unsupported)-1] ^= 1
	if decoded, err := Decode(unsupported); !errors.Is(err, ErrUnsupportedType) || decoded != nil {
		t.Fatalf("unsupported type with wrong checksum = %x, %v", decoded, err)
	}
	corrupt := referenceFrame([]byte("bad checksum"), CompressionTypeUncompressed)
	corrupt[len(corrupt)-1] ^= 1
	if decoded, err := Decode(corrupt); !errors.Is(err, ErrChecksumMismatch) || decoded != nil {
		t.Fatalf("bad checksum = %x, %v", decoded, err)
	}
}

func TestDecodeRejectsEveryOneBitTrailerMutation(t *testing.T) {
	valid := referenceFrame([]byte{0x10, 0x20, 0x30, 0x40}, CompressionTypeUncompressed)
	for byteIndex := 0; byteIndex < len(valid); byteIndex++ {
		for bit := uint(0); bit < 8; bit++ {
			changed := bytes.Clone(valid)
			changed[byteIndex] ^= 1 << bit
			decoded, err := Decode(changed)
			if decoded != nil || err == nil {
				t.Fatalf("accepted mutation at byte %d bit %d", byteIndex, bit)
			}
			if byteIndex < len(valid)-trailerBytes && !errors.Is(err, ErrChecksumMismatch) {
				t.Fatalf("payload mutation error = %v", err)
			}
			if byteIndex == len(valid)-trailerBytes && !errors.Is(err, ErrUnsupportedType) {
				t.Fatalf("type mutation error = %v", err)
			}
			if byteIndex > len(valid)-trailerBytes && !errors.Is(err, ErrChecksumMismatch) {
				t.Fatalf("checksum mutation error = %v", err)
			}
		}
	}
}

func TestMaximumAndZeroPayloadOwnership(t *testing.T) {
	if framed, err := FramedSize(0); err != nil || framed != trailerBytes {
		t.Fatalf("zero FramedSize = (%d, %v)", framed, err)
	}
	if framed, err := FramedSize(MaxPayloadBytes); err != nil || framed != MaxPayloadBytes+trailerBytes {
		t.Fatalf("maximum FramedSize = (%d, %v)", framed, err)
	}
	for _, payloadBytes := range []uint64{MaxPayloadBytes + 1, ^uint64(0)} {
		if framed, err := FramedSize(payloadBytes); !errors.Is(err, ErrPayloadTooLarge) || framed != 0 {
			t.Fatalf("FramedSize(%d) = (%d, %v), want zero and size refusal", payloadBytes, framed, err)
		}
	}
	for _, length := range []int{0, 1, 17, MaxPayloadBytes} {
		framed, err := Encode(bytes.Repeat([]byte{0x5a}, length))
		if err != nil {
			t.Fatal(err)
		}
		want, err := FramedSize(uint64(length))
		if err != nil || uint64(len(framed)) != want {
			t.Fatalf("length %d: Encode=%d FramedSize=(%d,%v)", length, len(framed), want, err)
		}
		decoded, err := Decode(framed)
		if err != nil || uint64(len(decoded))+trailerBytes != want {
			t.Fatalf("length %d: Decode=%d FramedSize=%d err=%v", length, len(decoded), want, err)
		}
	}

	zero, err := Encode(nil)
	if err != nil || len(zero) != trailerBytes {
		t.Fatalf("zero payload frame len=%d err=%v", len(zero), err)
	}
	decodedZero, err := Decode(zero)
	if err != nil || len(decodedZero) != 0 || decodedZero == nil {
		t.Fatalf("zero payload decode = %#v, %v", decodedZero, err)
	}
	payload := bytes.Repeat([]byte{0xa5}, MaxPayloadBytes)
	framed, err := Encode(payload)
	if err != nil || len(framed) != MaxPayloadBytes+trailerBytes {
		t.Fatalf("maximum payload frame len=%d err=%v", len(framed), err)
	}
	inputCopy := bytes.Clone(payload)
	payload[0] ^= 0xff
	if !bytes.Equal(framed[:MaxPayloadBytes], inputCopy) {
		t.Fatal("mutating Encode input changed frame")
	}
	decoded, err := Decode(framed)
	if err != nil || !bytes.Equal(decoded, inputCopy) {
		t.Fatalf("maximum Decode error/content mismatch: %v", err)
	}
	decoded[0] ^= 0xff
	if !bytes.Equal(framed[:MaxPayloadBytes], inputCopy) {
		t.Fatal("mutating Decode result changed input frame")
	}
}

func FuzzTrailerRoundTrip(f *testing.F) {
	f.Add([]byte("LevelDB block payload"))
	f.Add([]byte{})
	f.Add([]byte{0, 0xff, 1})
	f.Fuzz(func(t *testing.T, payload []byte) {
		if len(payload) > 4096 {
			t.Skip()
		}
		framed, err := Encode(payload)
		if err != nil {
			t.Fatal(err)
		}
		decoded, err := Decode(framed)
		if err != nil || !bytes.Equal(decoded, payload) {
			t.Fatalf("round trip mismatch: %v", err)
		}
		if len(framed) != len(payload)+trailerBytes || framed[len(payload)] != CompressionTypeUncompressed {
			t.Fatal("framed extent or type byte mismatch")
		}
	})
}

func FuzzFramedSize(f *testing.F) {
	f.Add(uint64(0))
	f.Add(uint64(MaxPayloadBytes))
	f.Add(uint64(MaxPayloadBytes + 1))
	f.Add(^uint64(0))
	f.Fuzz(func(t *testing.T, payloadBytes uint64) {
		framed, err := FramedSize(payloadBytes)
		if payloadBytes > MaxPayloadBytes {
			if framed != 0 || !errors.Is(err, ErrPayloadTooLarge) {
				t.Fatalf("oversized FramedSize(%d)=(%d,%v)", payloadBytes, framed, err)
			}
			return
		}
		if err != nil || framed != payloadBytes+trailerBytes {
			t.Fatalf("FramedSize(%d)=(%d,%v)", payloadBytes, framed, err)
		}
	})
}

func referenceFrame(payload []byte, compressionType byte) []byte {
	checksumInput := make([]byte, len(payload)+1)
	copy(checksumInput, payload)
	checksumInput[len(payload)] = compressionType
	checksum := crc32.Checksum(checksumInput, crc32.MakeTable(crc32.Castagnoli))
	masked := bits.RotateLeft32(checksum, -15) + checksumMask
	framed := make([]byte, len(payload)+trailerBytes)
	copy(framed, payload)
	framed[len(payload)] = compressionType
	binary.LittleEndian.PutUint32(framed[len(payload)+1:], masked)
	return framed
}
