package storagessttableindex

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math/rand"
	"testing"

	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
)

func TestCanonicalEmptyAndGoldenIndex(t *testing.T) {
	empty, err := Encode(nil)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(empty, []byte{0, 0, 0, 0, 1, 0, 0, 0}) {
		t.Fatalf("empty block = %x", empty)
	}
	entries := []Entry{{Key: []byte("k"), Handle: storagesstblockhandle.Handle{Offset: 1, Size: 2}}}
	got, err := Encode(entries)
	if err != nil {
		t.Fatal(err)
	}
	want := []byte{0, 1, 2, 'k', 1, 2, 0, 0, 0, 0, 1, 0, 0, 0}
	if !bytes.Equal(got, want) {
		t.Fatalf("block = %x, want %x", got, want)
	}
}

func TestEncodePreservesOpaqueOrderAndEveryRestart(t *testing.T) {
	entries := []Entry{
		{Key: []byte{0xff, 0x00, 0x80}, Handle: storagesstblockhandle.Handle{Offset: 0, Size: 0}},
		{Key: []byte("same"), Handle: storagesstblockhandle.Handle{Offset: 127, Size: 128}},
		{Key: []byte("same"), Handle: storagesstblockhandle.Handle{Offset: storagesstblockhandle.Unset - 1, Size: 16_384}},
		{Key: []byte{}, Handle: storagesstblockhandle.Handle{Offset: 1 << 63, Size: 1}},
	}
	encoded, err := Encode(entries)
	if err != nil {
		t.Fatal(err)
	}
	if len(encoded) < 8 || binary.LittleEndian.Uint32(encoded[len(encoded)-4:]) != uint32(len(entries)) {
		t.Fatal("restart count does not equal entry count")
	}
	decoded := decodeIndexIndependently(t, encoded)
	if len(decoded) != len(entries) {
		t.Fatalf("decoded %d entries, want %d", len(decoded), len(entries))
	}
	for index := range entries {
		if !bytes.Equal(decoded[index].Key, entries[index].Key) {
			t.Fatalf("entry %d key = %x, want %x", index, decoded[index].Key, entries[index].Key)
		}
		if decoded[index].Handle != entries[index].Handle {
			t.Fatalf("entry %d handle = %#v, want %#v", index, decoded[index].Handle, entries[index].Handle)
		}
	}
}

func TestEncodeRefusalsAreTypedAndReturnNoPartialPayload(t *testing.T) {
	unset := []Entry{{Key: []byte("x"), Handle: storagesstblockhandle.Handle{
		Offset: storagesstblockhandle.Unset, Size: 1,
	}}}
	if got, err := Encode(unset); got != nil || !errors.Is(err, storagesstblockhandle.ErrUnsetField) {
		t.Fatalf("unset = (%x, %v), want (nil, ErrUnsetField)", got, err)
	}
	tooLarge := []Entry{{Key: bytes.Repeat([]byte{'x'}, storagesstrestartblock.MaxBlockBytes+1),
		Handle: storagesstblockhandle.Handle{Offset: 0, Size: 0}}}
	if got, err := Encode(tooLarge); got != nil || err != storagesstrestartblock.ErrBlockTooLarge {
		t.Fatalf("oversized = (len %d, %v), want (nil, exact ErrBlockTooLarge)", len(got), err)
	}
	tooMany := make([]Entry, storagesstrestartblock.MaxEntries+1)
	if got, err := Encode(tooMany); got != nil || err != storagesstrestartblock.ErrTooManyEntries {
		t.Fatalf("too many = (len %d, %v), want (nil, exact ErrTooManyEntries)", len(got), err)
	}
	const keyAtCapacity = storagesstrestartblock.MaxBlockBytes - 15
	capacityEntry := []Entry{{Key: bytes.Repeat([]byte{'k'}, keyAtCapacity),
		Handle: storagesstblockhandle.Handle{Offset: 0, Size: 0}}}
	capacity, err := Encode(capacityEntry)
	if err != nil || len(capacity) != storagesstrestartblock.MaxBlockBytes {
		t.Fatalf("exact capacity = (len %d, %v)", len(capacity), err)
	}
	capacityEntry[0].Key = append(capacityEntry[0].Key, 'k')
	if payload, err := Encode(capacityEntry); payload != nil || err != storagesstrestartblock.ErrBlockTooLarge {
		t.Fatalf("over capacity = (len %d, %v), want nil and exact ErrBlockTooLarge", len(payload), err)
	}
}

func TestEncodeDetachesInputAndOutput(t *testing.T) {
	key := []byte{0, 1, 2}
	entries := []Entry{{Key: key, Handle: storagesstblockhandle.Handle{Offset: 11, Size: 22}}}
	first, err := Encode(entries)
	if err != nil {
		t.Fatal(err)
	}
	want := bytes.Clone(first)
	key[0] = 99
	entries[0].Key[1] = 88
	if !bytes.Equal(first, want) {
		t.Fatal("first output changed after input mutation")
	}
	first[0] ^= 0xff
	second, err := Encode(entries)
	if err != nil {
		t.Fatal(err)
	}
	decoded := decodeIndexIndependently(t, second)
	if !bytes.Equal(decoded[0].Key, []byte{99, 88, 2}) {
		t.Fatalf("second key = %x", decoded[0].Key)
	}
	if bytes.Equal(want, second) {
		t.Fatal("input mutation was not reflected in the subsequent encode")
	}
}

func TestBoundedIndependentModel(t *testing.T) {
	rng := rand.New(rand.NewSource(0x21_08))
	for trial := 0; trial < 512; trial++ {
		count := rng.Intn(24)
		entries := make([]Entry, count)
		for index := range entries {
			key := make([]byte, rng.Intn(12))
			if _, err := rng.Read(key); err != nil {
				t.Fatal(err)
			}
			entries[index] = Entry{
				Key: key,
				Handle: storagesstblockhandle.Handle{
					Offset: rng.Uint64() % storagesstblockhandle.Unset,
					Size:   rng.Uint64() % storagesstblockhandle.Unset,
				},
			}
		}
		encoded, err := Encode(entries)
		if err != nil {
			t.Fatal(err)
		}
		got := decodeIndexIndependently(t, encoded)
		if len(got) != len(entries) {
			t.Fatalf("trial %d entry count = %d, want %d", trial, len(got), len(entries))
		}
		for index := range entries {
			if !bytes.Equal(got[index].Key, entries[index].Key) || got[index].Handle != entries[index].Handle {
				t.Fatalf("trial %d entry %d mismatch", trial, index)
			}
		}
	}
}

func FuzzEncodeOpaqueIndex(f *testing.F) {
	f.Add([]byte("key"), uint64(1), uint64(2))
	f.Add([]byte{0, 0xff, 0x80}, storagesstblockhandle.Unset-1, uint64(1<<63))
	f.Add([]byte{}, uint64(0), uint64(0))
	f.Fuzz(func(t *testing.T, key []byte, offset, size uint64) {
		if len(key) > 16_384 {
			t.Skip()
		}
		if offset == storagesstblockhandle.Unset || size == storagesstblockhandle.Unset {
			t.Skip()
		}
		entries := []Entry{{Key: key, Handle: storagesstblockhandle.Handle{Offset: offset, Size: size}}}
		encoded, err := Encode(entries)
		if err != nil {
			t.Fatal(err)
		}
		got := decodeIndexIndependently(t, encoded)
		if len(got) != 1 || !bytes.Equal(got[0].Key, key) || got[0].Handle != entries[0].Handle {
			t.Fatal("round trip mismatch")
		}
	})
}

type decodedEntry struct {
	Key    []byte
	Handle storagesstblockhandle.Handle
}

// decodeIndexIndependently reads the interval-one wire structure directly.
func decodeIndexIndependently(t *testing.T, encoded []byte) []decodedEntry {
	t.Helper()
	if len(encoded) < 8 {
		t.Fatalf("restart block too short: %d", len(encoded))
	}
	restartCount := int(binary.LittleEndian.Uint32(encoded[len(encoded)-4:]))
	if restartCount < 1 || restartCount > storagesstrestartblock.MaxEntries {
		t.Fatalf("invalid restart count %d", restartCount)
	}
	footerSize := restartCount*4 + 4
	if footerSize > len(encoded) {
		t.Fatal("restart footer exceeds block")
	}
	dataEnd := len(encoded) - footerSize
	if restartCount == 1 && dataEnd == 0 {
		if binary.LittleEndian.Uint32(encoded[dataEnd:]) != 0 {
			t.Fatal("empty restart offset is not zero")
		}
		return []decodedEntry{}
	}
	entries := make([]decodedEntry, 0, restartCount)
	position := 0
	for index := 0; index < restartCount; index++ {
		if uint64(position) > uint64(^uint32(0)) || binary.LittleEndian.Uint32(encoded[dataEnd+index*4:]) != uint32(position) {
			t.Fatalf("restart %d offset mismatch", index)
		}
		shared, next := readUvarint(t, encoded[:dataEnd], position)
		position = next
		suffixLength, next := readUvarint(t, encoded[:dataEnd], position)
		position = next
		valueLength, next := readUvarint(t, encoded[:dataEnd], position)
		position = next
		if shared != 0 || suffixLength > uint64(dataEnd-position) {
			t.Fatalf("invalid interval-one key lengths at entry %d", index)
		}
		keyEnd := position + int(suffixLength)
		if valueLength > uint64(dataEnd-keyEnd) {
			t.Fatalf("invalid handle length at entry %d", index)
		}
		key := bytes.Clone(encoded[position:keyEnd])
		position = keyEnd
		handleBytes := encoded[position : position+int(valueLength)]
		handle, consumed, err := storagesstblockhandle.Decode(handleBytes)
		if err != nil || consumed != len(handleBytes) {
			t.Fatalf("decode handle %d: consumed %d of %d bytes: %v", index, consumed, len(handleBytes), err)
		}
		position += int(valueLength)
		entries = append(entries, decodedEntry{Key: key, Handle: handle})
	}
	if position != dataEnd {
		t.Fatalf("entry bytes end at %d, block data ends at %d", position, dataEnd)
	}
	return entries
}

func readUvarint(t *testing.T, input []byte, position int) (uint64, int) {
	t.Helper()
	if position < 0 || position >= len(input) {
		t.Fatal("truncated entry varint")
	}
	value, size := binary.Uvarint(input[position:])
	if size <= 0 {
		t.Fatalf("invalid entry varint: size %d", size)
	}
	return value, position + size
}
