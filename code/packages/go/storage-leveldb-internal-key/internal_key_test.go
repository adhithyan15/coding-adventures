package storageleveldbinternalkey

import (
	"bytes"
	"encoding/binary"
	"math"
	"testing"
)

func wireFor(user []byte, sequence uint64, kind byte) []byte {
	wire := make([]byte, len(user)+8)
	copy(wire, user)
	binary.LittleEndian.PutUint64(wire[len(user):], sequence<<8|uint64(kind))
	return wire
}

func TestParseRoundTripAndBorrowedCapacity(t *testing.T) {
	user := []byte{0, 0xff, 'x'}
	wire := wireFor(user, MaxSequence, byte(Value))
	got, err := Parse(wire)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(got.UserKey, user) || got.Sequence != MaxSequence || got.Kind != Value {
		t.Fatalf("Parse = %#v", got)
	}
	if cap(got.UserKey) != len(got.UserKey) {
		t.Fatalf("borrowed user capacity = %d, want %d", cap(got.UserKey), len(got.UserKey))
	}
	got.UserKey[0] = 7
	if wire[0] != 7 {
		t.Fatal("Parse did not borrow the user-key bytes")
	}
	encoded, err := Encode(got)
	if err != nil {
		t.Fatal(err)
	}
	got.UserKey[0] = 9
	if encoded[0] != 7 {
		t.Fatal("Encode retained the caller's user-key storage")
	}
	parsed, err := Parse(encoded)
	if err != nil || parsed.Sequence != MaxSequence || parsed.Kind != Value || parsed.UserKey[0] != 7 {
		t.Fatalf("encoded parse = %#v, %v", parsed, err)
	}
}

func TestParseAcceptsEmptyAndBinaryUsersAndBothKinds(t *testing.T) {
	for _, user := range [][]byte{nil, {}, {0, 1, 0xff}} {
		for _, kind := range []byte{byte(Deletion), byte(Value)} {
			got, err := Parse(wireFor(user, 0, kind))
			if err != nil || !bytes.Equal(got.UserKey, user) || got.Kind != Kind(kind) {
				t.Fatalf("Parse(%x) = %#v, %v", wireFor(user, 0, kind), got, err)
			}
		}
	}
}

func TestParseRefusalPrecedenceAndZeroResult(t *testing.T) {
	for length := 0; length < 8; length++ {
		got, err := Parse(make([]byte, length))
		if got.UserKey != nil || got.Sequence != 0 || got.Kind != 0 || err != ErrTruncated {
			t.Fatalf("length %d: Parse = %#v, %v", length, got, err)
		}
	}
	invalidKind := wireFor([]byte("user"), 10, 2)
	if got, err := Parse(invalidKind); got.UserKey != nil || got.Sequence != 0 || got.Kind != 0 || err != ErrKind {
		t.Fatalf("invalid kind: Parse = %#v, %v", got, err)
	}
}

func TestEncodeRefusalOrderAndNilResult(t *testing.T) {
	for _, test := range []struct {
		key  Key
		want error
	}{
		{Key{Sequence: MaxSequence + 1, Kind: 9}, ErrSequence},
		{Key{Sequence: 1, Kind: 9}, ErrKind},
	} {
		if got, err := Encode(test.key); got != nil || err != test.want {
			t.Fatalf("Encode(%#v) = %x, %v; want nil, %v", test.key, got, err, test.want)
		}
	}
}

func TestCompareInternalOrdering(t *testing.T) {
	ordered := [][]byte{
		wireFor([]byte{0}, 7, byte(Value)),
		wireFor([]byte{0}, 7, byte(Deletion)),
		wireFor([]byte{0}, 6, byte(Value)),
		wireFor([]byte{0, 0}, MaxSequence, byte(Value)),
		wireFor([]byte{1}, MaxSequence, byte(Value)),
	}
	for i := range ordered {
		for j := range ordered {
			got, err := Compare(ordered[i], ordered[j])
			if err != nil {
				t.Fatal(err)
			}
			want := 0
			if i < j {
				want = -1
			} else if i > j {
				want = 1
			}
			if got != want {
				t.Fatalf("Compare(%x,%x) = %d, want %d", ordered[i], ordered[j], got, want)
			}
		}
	}
}

func TestCompareLeftRefusalPrecedesRightAndReturnsZero(t *testing.T) {
	valid := wireFor([]byte("x"), 1, byte(Value))
	if got, err := Compare([]byte{1}, []byte{2}); got != 0 || err != ErrTruncated {
		t.Fatalf("left refusal = %d, %v", got, err)
	}
	if got, err := Compare(valid, []byte{2}); got != 0 || err != ErrTruncated {
		t.Fatalf("right refusal = %d, %v", got, err)
	}
	invalidKind := wireFor(nil, 0, 2)
	if got, err := Compare(invalidKind, []byte{2}); got != 0 || err != ErrKind {
		t.Fatalf("left kind refusal = %d, %v", got, err)
	}
}

func TestCompareTransitivityAcrossKindsSequencesAndPrefixes(t *testing.T) {
	var keys [][]byte
	for _, user := range [][]byte{nil, {0}, {0, 0}, {0, 1}, {0xff}} {
		for _, sequence := range []uint64{0, 1, 2, MaxSequence} {
			for _, kind := range []byte{byte(Deletion), byte(Value)} {
				keys = append(keys, wireFor(user, sequence, kind))
			}
		}
	}
	for _, a := range keys {
		for _, b := range keys {
			ab, err := Compare(a, b)
			if err != nil {
				t.Fatal(err)
			}
			for _, c := range keys {
				bc, err := Compare(b, c)
				if err != nil {
					t.Fatal(err)
				}
				if ab <= 0 && bc <= 0 {
					ac, err := Compare(a, c)
					if err != nil || ac > 0 {
						t.Fatalf("transitivity failed: %x <= %x <= %x, got %d %v", a, b, c, ac, err)
					}
				}
			}
		}
	}
}

func FuzzParseEncodeCompare(f *testing.F) {
	f.Add([]byte("user"), uint64(1), uint8(1))
	f.Add([]byte{}, uint64(math.MaxUint64>>8), uint8(0))
	f.Add([]byte{0, 0xff}, uint64(0), uint8(255))
	f.Add([]byte{}, uint64(0), uint8(0))
	f.Fuzz(func(t *testing.T, user []byte, sequence uint64, kind uint8) {
		if len(user) > 1<<16 {
			t.Skip()
		}
		wire := wireFor(user, sequence&MaxSequence, kind)
		parsed, err := Parse(wire)
		if kind > 1 {
			if parsed.UserKey != nil || parsed.Sequence != 0 || parsed.Kind != 0 || err != ErrKind {
				t.Fatalf("invalid kind parsed as %#v, %v", parsed, err)
			}
			return
		}
		if err != nil || !bytes.Equal(parsed.UserKey, user) || parsed.Sequence != sequence&MaxSequence || parsed.Kind != Kind(kind) {
			t.Fatalf("Parse = %#v, %v", parsed, err)
		}
		encoded, err := Encode(parsed)
		if err != nil || !bytes.Equal(encoded, wire) {
			t.Fatalf("Encode = %x, %v; want %x", encoded, err, wire)
		}
		if order, err := Compare(wire, encoded); order != 0 || err != nil {
			t.Fatalf("self compare = %d, %v", order, err)
		}
	})
}
