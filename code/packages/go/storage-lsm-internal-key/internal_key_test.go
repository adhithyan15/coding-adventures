package storagelsminternalkey

import (
	"bytes"
	"encoding/hex"
	"reflect"
	"testing"
)

func TestEncodeMatchesIndependentWireVectors(t *testing.T) {
	vectors := []struct {
		name     string
		user     []byte
		sequence uint64
		kind     Kind
		wantHex  string
	}{
		{"empty-delete-zero", []byte{}, 0, KindDeletion, "0000000000000000"},
		{"empty-value-zero", []byte{}, 0, KindValue, "0100000000000000"},
		{"prefix-one", []byte("a"), 1, KindValue, "610101000000000000"},
		{"non-ascii-delete-max", []byte{0x00, 0xff}, MaxSequence, KindDeletion, "00ff00ffffffffffffff"},
		{"value-max", []byte("x"), MaxSequence, KindValue, "7801ffffffffffffff"},
	}
	for _, vector := range vectors {
		t.Run(vector.name, func(t *testing.T) {
			want, err := hex.DecodeString(vector.wantHex)
			if err != nil {
				t.Fatal(err)
			}
			got, err := Encode(vector.user, vector.sequence, vector.kind)
			if err != nil || !bytes.Equal(got, want) {
				t.Fatalf("Encode=%x err=%v want=%x", got, err, want)
			}
			decoded, err := Decode(want)
			if err != nil || !bytes.Equal(decoded.UserKey, vector.user) || decoded.Sequence != vector.sequence || decoded.Kind != vector.kind {
				t.Fatalf("Decode=%+v err=%v", decoded, err)
			}
		})
	}
}

func TestCompareUsesAscendingUserAndDescendingNumericTag(t *testing.T) {
	cases := []struct {
		left, right Key
		want        int
	}{
		{Key{UserKey: []byte("a"), Sequence: 1, Kind: KindDeletion}, Key{UserKey: []byte("b"), Sequence: 99, Kind: KindValue}, -1},
		{Key{UserKey: []byte("a"), Sequence: 2, Kind: KindDeletion}, Key{UserKey: []byte("a"), Sequence: 1, Kind: KindValue}, -1},
		{Key{UserKey: []byte("a"), Sequence: 1, Kind: KindValue}, Key{UserKey: []byte("a"), Sequence: 1, Kind: KindDeletion}, -1},
		{Key{UserKey: []byte{0x00, 0xff}, Sequence: 1}, Key{UserKey: []byte{0x01}, Sequence: 0}, -1},
		{Key{UserKey: []byte("a"), Sequence: 1, Kind: KindDeletion}, Key{UserKey: []byte("a"), Sequence: 1, Kind: KindDeletion}, 0},
	}
	for _, test := range cases {
		left, err := Encode(test.left.UserKey, test.left.Sequence, test.left.Kind)
		if err != nil {
			t.Fatal(err)
		}
		right, err := Encode(test.right.UserKey, test.right.Sequence, test.right.Kind)
		if err != nil {
			t.Fatal(err)
		}
		got, err := Compare(left, right)
		if err != nil || got != test.want {
			t.Fatalf("Compare(%+v,%+v)=%d/%v want %d", test.left, test.right, got, err, test.want)
		}
		reverse, err := Compare(right, left)
		if err != nil || reverse != -test.want {
			t.Fatalf("reverse Compare=%d/%v want %d", reverse, err, -test.want)
		}
	}
}

func TestBoundedOrderingMatchesIndependentTupleOracle(t *testing.T) {
	keys := make([]Key, 0, 6*3*2)
	users := [][]byte{{}, {0x00}, {0x00, 0xff}, []byte("a"), []byte("aa"), {0xff}}
	sequences := []uint64{0, 1, MaxSequence}
	for _, user := range users {
		for _, sequence := range sequences {
			for _, kind := range []Kind{KindDeletion, KindValue} {
				keys = append(keys, Key{UserKey: user, Sequence: sequence, Kind: kind})
			}
		}
	}
	encoded := make([][]byte, len(keys))
	for index, key := range keys {
		var err error
		encoded[index], err = Encode(key.UserKey, key.Sequence, key.Kind)
		if err != nil {
			t.Fatal(err)
		}
	}
	for i := range keys {
		for j := range keys {
			got, err := Compare(encoded[i], encoded[j])
			if err != nil {
				t.Fatal(err)
			}
			want := tupleCompare(keys[i], keys[j])
			if got != want {
				t.Fatalf("pair %d/%d got %d want %d: %+v vs %+v", i, j, got, want, keys[i], keys[j])
			}
			back, err := Compare(encoded[j], encoded[i])
			if err != nil || back != -got {
				t.Fatalf("symmetry %d/%d: %d versus %d/%v", i, j, got, back, err)
			}
		}
	}
	for i := range keys {
		for j := range keys {
			ij, _ := Compare(encoded[i], encoded[j])
			if ij > 0 {
				continue
			}
			for k := range keys {
				jk, _ := Compare(encoded[j], encoded[k])
				ik, _ := Compare(encoded[i], encoded[k])
				if jk <= 0 && ik > 0 {
					t.Fatalf("transitivity failed for %+v, %+v, %+v", keys[i], keys[j], keys[k])
				}
			}
		}
	}
}

func TestRefusesMalformedWidthKindAndOverflowWithZeroResults(t *testing.T) {
	for size := 0; size < TagBytes; size++ {
		if got, err := Decode(make([]byte, size)); err != ErrInvalidKeyWidth || !reflect.ValueOf(got).IsZero() {
			t.Fatalf("Decode width %d=%+v/%v", size, got, err)
		}
	}
	oversized := make([]byte, MaxEncodedKeyBytes+1)
	if got, err := Decode(oversized); err != ErrEncodedKeyTooLarge || !reflect.ValueOf(got).IsZero() {
		t.Fatalf("oversized Decode=%+v/%v", got, err)
	}
	badKind := make([]byte, TagBytes)
	badKind[0] = 2
	if got, err := Decode(badKind); err != ErrUnknownKind || !reflect.ValueOf(got).IsZero() {
		t.Fatalf("bad-kind Decode=%+v/%v", got, err)
	}
	if got, err := Encode(nil, MaxSequence+1, KindValue); err != ErrSequenceOverflow || got != nil {
		t.Fatalf("overflow Encode=%x/%v", got, err)
	}
	if got, err := Encode(nil, 0, Kind(2)); err != ErrUnknownKind || got != nil {
		t.Fatalf("bad-kind Encode=%x/%v", got, err)
	}
	if got, err := Encode(make([]byte, MaxEncodedKeyBytes-TagBytes+1), MaxSequence+1, Kind(2)); err != ErrEncodedKeyTooLarge || got != nil {
		t.Fatalf("oversized Encode precedence=%x/%v", got, err)
	}
	valid, err := Encode([]byte("ok"), 1, KindValue)
	if err != nil {
		t.Fatal(err)
	}
	if got, err := Compare(badKind, valid); err != ErrUnknownKind || got != 0 {
		t.Fatalf("Compare invalid left=%d/%v", got, err)
	}
	if got, err := Compare(valid, badKind); err != ErrUnknownKind || got != 0 {
		t.Fatalf("Compare invalid right=%d/%v", got, err)
	}
}

func TestAcceptsExactWidthBoundaryAndDetachesBytes(t *testing.T) {
	user := bytes.Repeat([]byte{0x91}, MaxEncodedKeyBytes-TagBytes)
	encoded, err := Encode(user, MaxSequence, KindValue)
	if err != nil || len(encoded) != MaxEncodedKeyBytes {
		t.Fatalf("boundary Encode len=%d err=%v", len(encoded), err)
	}
	user[0] ^= 0xff
	if encoded[0] != 0x91 {
		t.Fatal("Encode aliases caller user bytes")
	}
	decoded, err := Decode(encoded)
	if err != nil || len(decoded.UserKey) != MaxEncodedKeyBytes-TagBytes {
		t.Fatalf("boundary Decode len=%d err=%v", len(decoded.UserKey), err)
	}
	decoded.UserKey[0] ^= 0xff
	if encoded[0] != 0x91 {
		t.Fatal("Decode aliases its encoded input")
	}
	if _, err := Encode(make([]byte, MaxEncodedKeyBytes-TagBytes+1), 0, KindDeletion); err != ErrEncodedKeyTooLarge {
		t.Fatalf("one-byte-over-limit error=%v", err)
	}
}

func TestRoundTripOwnsBytesAndPreservesEmptyKey(t *testing.T) {
	user := []byte{0x00, 0xc3, 0xa9, 0xff}
	encoded, err := Encode(user, 12345, KindDeletion)
	if err != nil {
		t.Fatal(err)
	}
	decoded, err := Decode(encoded)
	if err != nil || !bytes.Equal(decoded.UserKey, user) || decoded.Sequence != 12345 || decoded.Kind != KindDeletion {
		t.Fatalf("round trip=%+v err=%v", decoded, err)
	}
	encoded[0] ^= 1
	if bytes.Equal(decoded.UserKey, encoded[:len(user)]) {
		t.Fatal("decoded user key aliases the encoded buffer")
	}
	empty, err := Encode([]byte{}, 0, KindDeletion)
	if err != nil {
		t.Fatal(err)
	}
	emptyDecoded, err := Decode(empty)
	if err != nil || len(emptyDecoded.UserKey) != 0 {
		t.Fatalf("empty key round trip=%+v err=%v", emptyDecoded, err)
	}
}

func FuzzRoundTripAndTupleOrdering(f *testing.F) {
	f.Add([]byte{}, uint64(0), uint8(0), []byte("a"), uint64(0), uint8(1))
	f.Add([]byte{0x00, 0xff}, MaxSequence, uint8(1), []byte{0xff}, uint64(1), uint8(0))
	f.Add([]byte("prefix"), uint64(42), uint8(0), []byte("prefix"), uint64(42), uint8(1))
	f.Fuzz(func(t *testing.T, leftUser []byte, leftSequence uint64, leftKindByte uint8, rightUser []byte, rightSequence uint64, rightKindByte uint8) {
		leftUser = boundUser(leftUser)
		rightUser = boundUser(rightUser)
		leftSequence &= MaxSequence
		rightSequence &= MaxSequence
		leftKind := Kind(leftKindByte & 1)
		rightKind := Kind(rightKindByte & 1)
		left, err := Encode(leftUser, leftSequence, leftKind)
		if err != nil {
			t.Fatal(err)
		}
		decoded, err := Decode(left)
		if err != nil || !bytes.Equal(decoded.UserKey, leftUser) || decoded.Sequence != leftSequence || decoded.Kind != leftKind {
			t.Fatalf("round trip=%+v err=%v", decoded, err)
		}
		right, err := Encode(rightUser, rightSequence, rightKind)
		if err != nil {
			t.Fatal(err)
		}
		got, err := Compare(left, right)
		if err != nil || got != tupleCompare(Key{leftUser, leftSequence, leftKind}, Key{rightUser, rightSequence, rightKind}) {
			t.Fatalf("tuple comparison=%d/%v", got, err)
		}
		if got, err := Compare(right, left); err != nil || got != -tupleCompare(Key{leftUser, leftSequence, leftKind}, Key{rightUser, rightSequence, rightKind}) {
			t.Fatalf("reverse tuple comparison=%d/%v", got, err)
		}
	})
}

func tupleCompare(left, right Key) int {
	if order := bytes.Compare(left.UserKey, right.UserKey); order != 0 {
		return order
	}
	leftTag := left.Sequence<<8 | uint64(left.Kind)
	rightTag := right.Sequence<<8 | uint64(right.Kind)
	if leftTag > rightTag {
		return -1
	}
	if leftTag < rightTag {
		return 1
	}
	return 0
}

func boundUser(user []byte) []byte {
	if len(user) > MaxEncodedKeyBytes-TagBytes {
		return user[:MaxEncodedKeyBytes-TagBytes]
	}
	return user
}
