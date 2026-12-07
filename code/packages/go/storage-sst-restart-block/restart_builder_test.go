package storagesstrestartblock

import (
	"bytes"
	"errors"
	"testing"
)

func TestBuilderSnapshotsMatchEncoderAndIndependentWire(t *testing.T) {
	entries := []Entry{
		{Key: []byte("prefix-a"), Value: []byte{0, 0xff}},
		{Key: []byte("prefix-b"), Value: nil},
		{Key: []byte("other"), Value: []byte("value")},
		{Key: []byte("other"), Value: []byte{}},
		{Key: []byte{0xff, 0, 1}, Value: []byte{7}},
	}
	for _, interval := range []int{1, 2, 3, 8} {
		builder, err := NewBuilder(interval)
		if err != nil {
			t.Fatal(err)
		}
		for index, entry := range entries {
			if err := builder.Add(entry); err != nil {
				t.Fatalf("interval %d Add %d: %v", interval, index, err)
			}
			snapshot := builder.Snapshot()
			want, err := Encode(entries[:index+1], interval)
			if err != nil || !bytes.Equal(snapshot, want) {
				t.Fatalf("interval %d prefix %d differs from Encode: %v", interval, index+1, err)
			}
			if independent := referenceEncode(entries[:index+1], interval); !bytes.Equal(snapshot, independent) {
				t.Fatalf("interval %d prefix %d differs from independent wire", interval, index+1)
			}
		}
		block, err := Open(builder.Snapshot())
		if err != nil {
			t.Fatalf("interval %d Snapshot rejected by Open: %v", interval, err)
		}
		cursor := block.Cursor()
		for index, want := range entries {
			got, ok := cursor.Next()
			if !ok || !bytes.Equal(got.Key, want.Key) || !bytes.Equal(got.Value, want.Value) {
				t.Fatalf("interval %d decoded entry %d = %#v, %v", interval, index, got, ok)
			}
		}
		if _, ok := cursor.Next(); ok {
			t.Fatalf("interval %d has an extra decoded entry", interval)
		}
	}
}

func TestBuilderEmptySnapshotsAndIntervalValidation(t *testing.T) {
	var zero Builder
	if err := zero.Add(Entry{}); !errors.Is(err, ErrInvalidRestartInterval) {
		t.Fatalf("zero-value Add error = %v, want interval refusal", err)
	}
	if want := []byte{0, 0, 0, 0, 1, 0, 0, 0}; !bytes.Equal(zero.Snapshot(), want) {
		t.Fatalf("zero-value snapshot = %x, want canonical empty block", zero.Snapshot())
	}
	var nilBuilder *Builder
	if err := nilBuilder.Add(Entry{}); !errors.Is(err, ErrNilBuilder) {
		t.Fatalf("nil builder Add error = %v, want nil builder refusal", err)
	}
	if builder, err := NewBuilder(0); builder != nil || !errors.Is(err, ErrInvalidRestartInterval) {
		t.Fatalf("NewBuilder(0) = %v, %v", builder, err)
	}
	if builder, err := NewBuilder(MaxRestartInterval + 1); builder != nil || !errors.Is(err, ErrInvalidRestartInterval) {
		t.Fatalf("NewBuilder(over limit) = %v, %v", builder, err)
	}
	builder, err := NewBuilder(7)
	if err != nil {
		t.Fatal(err)
	}
	want := []byte{0, 0, 0, 0, 1, 0, 0, 0}
	first := builder.Snapshot()
	if !bytes.Equal(first, want) {
		t.Fatalf("empty snapshot = %x, want %x", first, want)
	}
	first[0] = 0xff
	second := builder.Snapshot()
	if !bytes.Equal(second, want) {
		t.Fatalf("mutating snapshot changed builder: %x", second)
	}
}

func TestBuilderOwnsInputsAndPreservesStateAfterRefusal(t *testing.T) {
	builder, err := NewBuilder(8)
	if err != nil {
		t.Fatal(err)
	}
	priorKey := bytes.Repeat([]byte{'p'}, 4096)
	if err := builder.Add(Entry{Key: priorKey, Value: []byte("prior")}); err != nil {
		t.Fatal(err)
	}
	priorKey[0] = 'x'
	before := builder.Snapshot()
	failedValue := bytes.Repeat([]byte{'v'}, MaxBlockBytes-100)
	if err := builder.Add(Entry{Key: bytes.Repeat([]byte{'p'}, 4096), Value: failedValue}); !errors.Is(err, ErrBlockTooLarge) {
		t.Fatalf("oversized Add error = %v, want size refusal", err)
	}
	if after := builder.Snapshot(); !bytes.Equal(after, before) {
		t.Fatal("refused Add changed prior bytes")
	}
	accepted := Entry{Key: append(bytes.Repeat([]byte{'p'}, 4096), 'q'), Value: []byte{1, 2}}
	acceptedKey := bytes.Clone(accepted.Key)
	acceptedValue := bytes.Clone(accepted.Value)
	if err := builder.Add(accepted); err != nil {
		t.Fatal(err)
	}
	accepted.Key[0] = 'x'
	accepted.Value[0] = 'x'
	want, err := Encode([]Entry{
		{Key: bytes.Repeat([]byte{'p'}, 4096), Value: []byte("prior")},
		{Key: acceptedKey, Value: acceptedValue},
	}, 8)
	if err != nil {
		t.Fatal(err)
	}
	if got := builder.Snapshot(); !bytes.Equal(got, want) {
		t.Fatal("accepted entry or earlier source mutation changed builder encoding")
	}
}

func TestBuilderRefusalAccountsForFooterGrowthAndKeepsSnapshot(t *testing.T) {
	builder, err := NewBuilder(1)
	if err != nil {
		t.Fatal(err)
	}
	entry := Entry{Key: bytes.Repeat([]byte{'z'}, MaxBlockBytes-13)}
	if err := builder.Add(entry); err != nil {
		t.Fatalf("exact limit Add: %v", err)
	}
	exact := builder.Snapshot()
	if len(exact) != MaxBlockBytes {
		t.Fatalf("exact snapshot length = %d, want %d", len(exact), MaxBlockBytes)
	}
	if err := builder.Add(Entry{}); !errors.Is(err, ErrBlockTooLarge) {
		t.Fatalf("footer-growth Add error = %v, want size refusal", err)
	}
	if got := builder.Snapshot(); !bytes.Equal(got, exact) {
		t.Fatal("footer-growth refusal changed snapshot")
	}
}

func TestBuilderCountLimitRefusalIsAtomic(t *testing.T) {
	builder, err := NewBuilder(MaxEntries)
	if err != nil {
		t.Fatal(err)
	}
	entries := make([]Entry, MaxEntries)
	for index := range entries {
		entries[index] = Entry{Key: []byte{}, Value: []byte{}}
		if err := builder.Add(entries[index]); err != nil {
			t.Fatalf("Add %d: %v", index, err)
		}
	}
	before := builder.Snapshot()
	if err := builder.Add(Entry{Key: []byte("oversized too"), Value: bytes.Repeat([]byte{1}, MaxBlockBytes)}); !errors.Is(err, ErrTooManyEntries) {
		t.Fatalf("over-count Add error = %v, want count refusal precedence", err)
	}
	if after := builder.Snapshot(); !bytes.Equal(after, before) {
		t.Fatal("over-count refusal changed builder")
	}
	want, err := Encode(entries, MaxEntries)
	if err != nil || !bytes.Equal(before, want) {
		t.Fatalf("maximum-count builder differs from Encode: %v", err)
	}
}

func FuzzBuilderMatchesEncoder(f *testing.F) {
	f.Add([]byte("prefix-prefix-other"), byte(3))
	f.Add([]byte{}, byte(1))
	f.Fuzz(func(t *testing.T, input []byte, intervalByte byte) {
		if len(input) > 2048 {
			t.Skip()
		}
		interval := int(intervalByte%16) + 1
		count := len(input) % 32
		entries := make([]Entry, count)
		builder, err := NewBuilder(interval)
		if err != nil {
			t.Fatal(err)
		}
		for index := range entries {
			start := index * len(input) / max(count, 1)
			end := (index + 1) * len(input) / max(count, 1)
			chunk := input[start:end]
			keyLength := len(chunk) / 2
			entries[index] = Entry{Key: bytes.Clone(chunk[:keyLength]), Value: bytes.Clone(chunk[keyLength:])}
			if err := builder.Add(entries[index]); err != nil {
				t.Fatalf("small generated Add %d: %v", index, err)
			}
		}
		got := builder.Snapshot()
		want, err := Encode(entries, interval)
		if err != nil || !bytes.Equal(got, want) {
			t.Fatalf("builder differs from Encode: %v", err)
		}
	})
}
