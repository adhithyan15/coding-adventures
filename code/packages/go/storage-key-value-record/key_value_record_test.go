package storagekeyvaluerecord

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math/rand"
	"testing"
)

const modelMaxPageBytes = 65_536

func modelEncode(key, value []byte) ([]byte, error) {
	if len(key) > modelMaxPageBytes-4 || len(value) > modelMaxPageBytes-4-len(key) {
		return nil, ErrRecordWidth
	}
	result := make([]byte, 4+len(key)+len(value))
	for i := 0; i < 4; i++ {
		result[i] = byte(uint32(len(key)) >> (8 * i))
	}
	copy(result[4:4+len(key)], key)
	copy(result[4+len(key):], value)
	return result, nil
}

func modelDecode(record []byte) ([]byte, []byte, error) {
	if len(record) < 4 || len(record) > modelMaxPageBytes {
		return nil, nil, ErrRecordWidth
	}
	length := uint64(record[0]) | uint64(record[1])<<8 | uint64(record[2])<<16 | uint64(record[3])<<24
	available := uint64(len(record) - 4)
	if length > available {
		return nil, nil, ErrKeyLength
	}
	keyEnd := 4 + int(length)
	return append([]byte(nil), record[4:keyEnd]...), append([]byte(nil), record[keyEnd:]...), nil
}

func decodeWithoutPanic(t *testing.T, record []byte) (key, value []byte, err error) {
	t.Helper()
	defer func() {
		if recovered := recover(); recovered != nil {
			t.Fatalf("Decode panicked instead of returning ErrKeyLength: %v", recovered)
		}
	}()
	return Decode(record)
}

func TestExactOpaqueVector(t *testing.T) {
	key := []byte{0x00, 0xff, 0x17}
	value := []byte{0x80, 0x00}
	want := []byte{3, 0, 0, 0, 0x00, 0xff, 0x17, 0x80, 0x00}
	got, err := Encode(key, value)
	if err != nil || !bytes.Equal(got, want) {
		t.Fatalf("Encode differs from independent vector: got=%x err=%v want=%x", got, err, want)
	}
	decodedKey, decodedValue, err := Decode(want)
	if err != nil || !bytes.Equal(decodedKey, key) || !bytes.Equal(decodedValue, value) {
		t.Fatalf("Decode=(%x,%x,%v)", decodedKey, decodedValue, err)
	}
	if binary.LittleEndian.Uint32(got[:4]) != 3 {
		t.Fatalf("key length header=%x", got[:4])
	}
}

func TestEveryOctetIsOpaque(t *testing.T) {
	key := make([]byte, 256)
	value := make([]byte, 256)
	for i := 0; i < 256; i++ {
		key[i] = byte(i)
		value[i] = byte(255 - i)
	}
	want, err := modelEncode(key, value)
	if err != nil {
		t.Fatal(err)
	}
	got, err := Encode(key, value)
	if err != nil || !bytes.Equal(got, want) {
		t.Fatalf("opaque byte vector Encode differs: %v", err)
	}
	decodedKey, decodedValue, err := Decode(got)
	if err != nil || !bytes.Equal(decodedKey, key) || !bytes.Equal(decodedValue, value) {
		t.Fatalf("opaque byte vector Decode differs: %v", err)
	}
}

func TestEmptyComponentsAndKeyConsumesTail(t *testing.T) {
	for _, test := range []struct {
		name  string
		key   []byte
		value []byte
	}{
		{name: "both empty"},
		{name: "empty key", value: []byte{0, 1, 0xff}},
		{name: "empty value", key: []byte{1, 0, 2}},
	} {
		t.Run(test.name, func(t *testing.T) {
			record, err := Encode(test.key, test.value)
			if err != nil {
				t.Fatal(err)
			}
			key, value, err := Decode(record)
			if err != nil || !bytes.Equal(key, test.key) || !bytes.Equal(value, test.value) {
				t.Fatalf("Decode=(%x,%x,%v)", key, value, err)
			}
			if len(test.key) == 0 && key != nil || len(test.value) == 0 && value != nil {
				t.Fatal("empty component is not returned as nil")
			}
		})
	}
	// A key may consume every byte after the header, leaving an empty value.
	key, value, err := Decode([]byte{3, 0, 0, 0, 7, 8, 9})
	if err != nil || !bytes.Equal(key, []byte{7, 8, 9}) || value != nil {
		t.Fatalf("tail key decode=(%x,%x,%v)", key, value, err)
	}
}

func TestOverlappingInputsAndReturnedOwnership(t *testing.T) {
	backing := []byte("abcdef")
	record, err := Encode(backing[:4], backing[2:])
	if err != nil || !bytes.Equal(record, []byte{4, 0, 0, 0, 'a', 'b', 'c', 'd', 'c', 'd', 'e', 'f'}) {
		t.Fatalf("overlap Encode=%x, %v", record, err)
	}
	backing[0] = 'X'
	if !bytes.Equal(record[4:], []byte("abcdcdef")) {
		t.Fatalf("encoded record aliases input: %q", record[4:])
	}
	key, value, err := Decode(record)
	if err != nil {
		t.Fatal(err)
	}
	record[4] = 'Y'
	if !bytes.Equal(key, []byte("abcd")) || !bytes.Equal(value, []byte("cdef")) {
		t.Fatalf("decoded bytes alias record: %q %q", key, value)
	}
	key[0], value[0] = 'K', 'V'
	if record[4] != 'Y' || record[8] != 'c' {
		t.Fatal("returned component mutation changed input record")
	}
}

func TestMaximumWidthAndOnePast(t *testing.T) {
	key := bytes.Repeat([]byte{0xa5}, modelMaxPageBytes-4)
	record, err := Encode(key, nil)
	if err != nil || len(record) != modelMaxPageBytes || binary.LittleEndian.Uint32(record[:4]) != uint32(len(key)) {
		t.Fatalf("maximum-width Encode len=%d err=%v", len(record), err)
	}
	decodedKey, decodedValue, err := Decode(record)
	if err != nil || !bytes.Equal(decodedKey, key) || decodedValue != nil {
		t.Fatalf("maximum-width Decode key=%d value=%#v err=%v", len(decodedKey), decodedValue, err)
	}
	if got, err := Encode(key, []byte{1}); got != nil || err != ErrRecordWidth {
		t.Fatalf("one-past Encode=(%v,%v)", len(got), err)
	}
	if _, _, err := Decode(make([]byte, modelMaxPageBytes+1)); err != ErrRecordWidth {
		t.Fatalf("one-past decode width error=%v", err)
	}
}

func TestRefusalOrderAndMalformedUnsignedLengths(t *testing.T) {
	if got, err := Encode(bytes.Repeat([]byte{1}, modelMaxPageBytes-3), nil); got != nil || err != ErrRecordWidth {
		t.Fatalf("overwide key=(%v,%v)", len(got), err)
	}
	for _, test := range []struct {
		name   string
		record []byte
		want   error
	}{
		{"short header", []byte{0, 0, 0}, ErrRecordWidth},
		{"length one past available", []byte{2, 0, 0, 0, 7}, ErrKeyLength},
		{"uint32 high bit", []byte{0, 0, 0, 0x80}, ErrKeyLength},
		{"uint32 maximum", []byte{0xff, 0xff, 0xff, 0xff}, ErrKeyLength},
	} {
		t.Run(test.name, func(t *testing.T) {
			key, value, err := decodeWithoutPanic(t, test.record)
			if key != nil || value != nil || err != test.want {
				t.Fatalf("Decode=(%x,%x,%v), want nil,nil,%v", key, value, err, test.want)
			}
		})
	}
}

func TestIndependentWidthModel(t *testing.T) {
	for keyLength := 0; keyLength <= 80; keyLength++ {
		for valueLength := 0; valueLength <= 80; valueLength++ {
			key := make([]byte, keyLength)
			value := make([]byte, valueLength)
			for i := range key {
				key[i] = byte(i*17 + keyLength)
			}
			for i := range value {
				value[i] = byte(i*31 + valueLength)
			}
			want, wantErr := modelEncode(key, value)
			got, gotErr := Encode(key, value)
			if !errors.Is(gotErr, wantErr) || !bytes.Equal(got, want) {
				t.Fatalf("lengths %d/%d Encode differs", keyLength, valueLength)
			}
			if wantErr == nil {
				modelKey, modelValue, modelErr := modelDecode(want)
				decodedKey, decodedValue, decodeErr := Decode(got)
				if !errors.Is(decodeErr, modelErr) || !bytes.Equal(decodedKey, modelKey) || !bytes.Equal(decodedValue, modelValue) {
					t.Fatalf("lengths %d/%d Decode differs", keyLength, valueLength)
				}
			}
		}
	}
}

func TestSeededOpaquePairs(t *testing.T) {
	rng := rand.New(rand.NewSource(10103))
	for run := 0; run < 5000; run++ {
		key := make([]byte, rng.Intn(512))
		value := make([]byte, rng.Intn(512))
		_, _ = rng.Read(key)
		_, _ = rng.Read(value)
		want, wantErr := modelEncode(key, value)
		got, gotErr := Encode(key, value)
		if !errors.Is(gotErr, wantErr) || !bytes.Equal(got, want) {
			t.Fatalf("seeded pair %d Encode differs", run)
		}
		decodedKey, decodedValue, err := Decode(got)
		if err != nil || !bytes.Equal(decodedKey, key) || !bytes.Equal(decodedValue, value) {
			t.Fatalf("seeded pair %d Decode differs", run)
		}
	}
}

func FuzzKeyValueMatchesModel(f *testing.F) {
	f.Add([]byte{0, 0xff, 1}, []byte{0, 2}, []byte{3, 0, 0, 0, 'a', 'b', 'c'})
	f.Add([]byte{}, []byte{}, []byte{0xff, 0xff, 0xff, 0xff})
	f.Fuzz(func(t *testing.T, key, value, record []byte) {
		if len(key) > modelMaxPageBytes+1 {
			key = key[:modelMaxPageBytes+1]
		}
		if len(value) > modelMaxPageBytes+1 {
			value = value[:modelMaxPageBytes+1]
		}
		if len(record) > modelMaxPageBytes+1 {
			record = record[:modelMaxPageBytes+1]
		}
		wantRecord, wantEncodeErr := modelEncode(key, value)
		gotRecord, gotEncodeErr := Encode(key, value)
		if !errors.Is(gotEncodeErr, wantEncodeErr) || !bytes.Equal(gotRecord, wantRecord) {
			t.Fatal("Encode differs from byte model")
		}
		wantKey, wantValue, wantDecodeErr := modelDecode(record)
		gotKey, gotValue, gotDecodeErr := Decode(record)
		if !errors.Is(gotDecodeErr, wantDecodeErr) || !bytes.Equal(gotKey, wantKey) || !bytes.Equal(gotValue, wantValue) {
			t.Fatal("Decode differs from byte model")
		}
	})
}
