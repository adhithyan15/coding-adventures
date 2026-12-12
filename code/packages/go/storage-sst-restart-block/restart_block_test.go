package storagesstrestartblock

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math/rand"
	"testing"
)

func TestIndependentLevelDBGoldenVector(t *testing.T) {
	entries := []Entry{
		{Key: []byte("a"), Value: []byte{1}},
		{Key: []byte("ab"), Value: []byte{2, 3}},
	}
	got, err := Encode(entries, 2)
	if err != nil {
		t.Fatal(err)
	}
	want := []byte{
		0x00, 0x01, 0x01, 0x61, 0x01,
		0x01, 0x01, 0x02, 0x62, 0x02, 0x03,
		0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
	}
	if !bytes.Equal(got, want) {
		t.Fatalf("Encode = % x, want % x", got, want)
	}
}

func TestEmptyBlockAndRestartIntervalOne(t *testing.T) {
	empty, err := Encode(nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	if want := []byte{0, 0, 0, 0, 1, 0, 0, 0}; !bytes.Equal(empty, want) {
		t.Fatalf("empty block = % x, want % x", empty, want)
	}
	entries := []Entry{
		{Key: []byte("same"), Value: []byte("x")},
		{Key: []byte("same"), Value: []byte("y")},
	}
	got, err := Encode(entries, 1)
	if err != nil {
		t.Fatal(err)
	}
	if want := referenceEncode(entries, 1); !bytes.Equal(got, want) {
		t.Fatalf("interval-one block = % x, want % x", got, want)
	}
	// The identical non-restart key has an empty suffix, which is valid.
	got, err = Encode(entries, 2)
	if err != nil {
		t.Fatal(err)
	}
	if got[9] != 0 {
		t.Fatalf("identical-key suffix length byte = %d, want zero", got[9])
	}
	identicalEmpty := []Entry{{}, {}}
	got, err = Encode(identicalEmpty, 1)
	if err != nil || !bytes.Equal(got, referenceEncode(identicalEmpty, 1)) {
		t.Fatalf("empty-key restarts = %x, %v", got, err)
	}
}

func TestVarint127And128Boundaries(t *testing.T) {
	for _, length := range []int{127, 128} {
		entry := Entry{Key: bytes.Repeat([]byte{'k'}, length)}
		got, err := Encode([]Entry{entry}, 1)
		if err != nil {
			t.Fatal(err)
		}
		if want := referenceEncode([]Entry{entry}, 1); !bytes.Equal(got, want) {
			t.Fatalf("key length %d = %x, want independent model %x", length, got, want)
		}
		if length == 127 && (got[1] != 0x7f || got[2] != 0) {
			t.Fatalf("127-byte field prefix = % x, want 7f 00", got[:3])
		}
		if length == 128 && (got[1] != 0x80 || got[2] != 0x01 || got[3] != 0) {
			t.Fatalf("128-byte field prefix = % x, want 80 01 00", got[:4])
		}
	}
	value := Entry{Value: bytes.Repeat([]byte{0xa5}, 128)}
	got, err := Encode([]Entry{value}, 1)
	if err != nil {
		t.Fatal(err)
	}
	if got[2] != 0x80 || got[3] != 0x01 {
		t.Fatalf("128-byte value length varint = % x, want 80 01", got[:4])
	}
	sharedEntries := []Entry{{Key: bytes.Repeat([]byte{'p'}, 128)}, {Key: bytes.Repeat([]byte{'p'}, 129)}}
	got, err = Encode(sharedEntries, 2)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Contains(got, []byte{0x80, 0x01}) {
		t.Fatalf("128-byte shared-prefix varint absent from % x", got)
	}
}

func TestChangingPrefixesAndInputOrderMatchIndependentModel(t *testing.T) {
	entries := []Entry{
		{Key: []byte("prefix-one"), Value: []byte{0, 0xff}},
		{Key: []byte("prefix-two"), Value: []byte{}},
		{Key: []byte("prelude"), Value: []byte("v")},
		{Key: []byte{0xff, 0x00}, Value: []byte{9}},
		{Key: []byte("a"), Value: []byte("out-of-order input is preserved")},
	}
	for _, interval := range []int{1, 2, 3, 7} {
		got, err := Encode(entries, interval)
		if err != nil {
			t.Fatal(err)
		}
		if want := referenceEncode(entries, interval); !bytes.Equal(got, want) {
			t.Errorf("interval %d output differs from independent model", interval)
		}
	}
}

func TestEncodeOwnsOutputAndDetachesAllInputs(t *testing.T) {
	key := []byte{0x00, 0x81, 0xff}
	value := []byte{0x10, 0x20}
	entries := []Entry{{Key: key, Value: value}}
	block, err := Encode(entries, 1)
	if err != nil {
		t.Fatal(err)
	}
	unchanged := bytes.Clone(block)
	key[0] ^= 0xff
	value[0] ^= 0xff
	entries[0].Key = []byte("reassigned")
	if !bytes.Equal(block, unchanged) {
		t.Fatal("mutating input slices changed encoded block")
	}
	block[0] ^= 0xff
	if bytes.Equal(block, unchanged) {
		t.Fatal("output block did not provide independently owned storage")
	}
}

func TestIntervalCountAndSizeRefusalPrecedence(t *testing.T) {
	overCount := make([]Entry, MaxEntries+1)
	for index := range overCount {
		overCount[index] = Entry{Key: []byte{byte(index)}}
	}
	overCount[0].Key = bytes.Repeat([]byte{'z'}, MaxBlockBytes+1)
	for _, invalid := range []int{-1, 0, MaxRestartInterval + 1} {
		got, err := Encode(overCount, invalid)
		if !errors.Is(err, ErrInvalidRestartInterval) || got != nil {
			t.Errorf("Encode(interval=%d, overcount/oversize) = %v, %v, want nil and interval error", invalid, got, err)
		}
	}
	got, err := Encode(overCount, MaxRestartInterval)
	if !errors.Is(err, ErrTooManyEntries) || got != nil {
		t.Fatalf("over-count Encode = %v, %v, want nil and count error", got, err)
	}
	tooLarge := []Entry{{Key: bytes.Repeat([]byte{'x'}, MaxBlockBytes)}}
	got, err = Encode(tooLarge, 1)
	if !errors.Is(err, ErrBlockTooLarge) || got != nil {
		t.Fatalf("oversize Encode = %v, %v, want nil and size error", got, err)
	}
}

func TestExactBlockSizeLimitAndEntryCountLimit(t *testing.T) {
	keyLength := MaxBlockBytes - 13
	entry := []Entry{{Key: bytes.Repeat([]byte{0x5a}, keyLength)}}
	block, err := Encode(entry, 1)
	if err != nil || len(block) != MaxBlockBytes {
		t.Fatalf("exact-size block length=%d err=%v, want %d and nil", len(block), err, MaxBlockBytes)
	}
	if binary.LittleEndian.Uint32(block[len(block)-8:]) != 0 || binary.LittleEndian.Uint32(block[len(block)-4:]) != 1 {
		t.Fatal("exact-size footer has wrong restart offset or count")
	}
	entry[0].Key = append(entry[0].Key, 0)
	if got, err := Encode(entry, 1); !errors.Is(err, ErrBlockTooLarge) || got != nil {
		t.Fatalf("one-byte-over block = %v, %v, want nil and size error", got, err)
	}
	maximumCount := make([]Entry, MaxEntries)
	block, err = Encode(maximumCount, MaxEntries)
	if err != nil || len(block) == 0 {
		t.Fatalf("maximum entry count Encode len=%d err=%v", len(block), err)
	}
}

func TestBoundedGeneratedBlocksMatchIndependentEncoder(t *testing.T) {
	for seed := range 40 {
		rng := rand.New(rand.NewSource(int64(71_900 + seed)))
		entries := make([]Entry, rng.Intn(33))
		for index := range entries {
			key := make([]byte, rng.Intn(20))
			value := make([]byte, rng.Intn(25))
			rng.Read(key)
			rng.Read(value)
			entries[index] = Entry{Key: key, Value: value}
		}
		interval := rng.Intn(8) + 1
		got, err := Encode(entries, interval)
		if err != nil {
			t.Fatalf("seed=%d Encode: %v", seed, err)
		}
		if want := referenceEncode(entries, interval); !bytes.Equal(got, want) {
			t.Fatalf("seed=%d interval=%d output differs from independent encoder", seed, interval)
		}
	}
}

func referenceEncode(entries []Entry, interval int) []byte {
	out := make([]byte, 0)
	restarts := []uint32{0}
	for index, entry := range entries {
		if index > 0 && index%interval == 0 {
			restarts = append(restarts, uint32(len(out)))
		}
		shared := 0
		if index%interval != 0 {
			for shared < len(entries[index-1].Key) && shared < len(entry.Key) && entries[index-1].Key[shared] == entry.Key[shared] {
				shared++
			}
		}
		appendReferenceVarint(&out, uint32(shared))
		appendReferenceVarint(&out, uint32(len(entry.Key)-shared))
		appendReferenceVarint(&out, uint32(len(entry.Value)))
		out = append(out, entry.Key[shared:]...)
		out = append(out, entry.Value...)
	}
	for _, offset := range restarts {
		var word [4]byte
		binary.LittleEndian.PutUint32(word[:], offset)
		out = append(out, word[:]...)
	}
	var count [4]byte
	binary.LittleEndian.PutUint32(count[:], uint32(len(restarts)))
	return append(out, count[:]...)
}

func appendReferenceVarint(destination *[]byte, value uint32) {
	for value >= 0x80 {
		*destination = append(*destination, byte(value)|0x80)
		value >>= 7
	}
	*destination = append(*destination, byte(value))
}

func FuzzEncodeMatchesIndependentModel(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3, 0xff, 4, 5, 6, 1, 7, 8, 9})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 512 {
			data = data[:512]
		}
		interval := 1
		if len(data) > 0 {
			interval = int(data[0]%16) + 1
		}
		entries := make([]Entry, 0, len(data)/4)
		for offset := 1; offset+3 < len(data); offset += 4 {
			keyLength := int(data[offset] % 12)
			valueLength := int(data[offset+1] % 12)
			key := make([]byte, keyLength)
			value := make([]byte, valueLength)
			for index := range key {
				key[index] = data[(offset+2+index)%len(data)]
			}
			for index := range value {
				value[index] = data[(offset+3+index)%len(data)]
			}
			entries = append(entries, Entry{Key: key, Value: value})
		}
		got, err := Encode(entries, interval)
		if err != nil {
			t.Fatal(err)
		}
		if want := referenceEncode(entries, interval); !bytes.Equal(got, want) {
			t.Fatalf("interval=%d got=%x want=%x", interval, got, want)
		}
	})
}
