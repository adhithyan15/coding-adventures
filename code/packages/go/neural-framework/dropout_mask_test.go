package neuralframework_test

import (
	"bytes"
	"errors"
	"math"
	"math/big"
	"math/rand"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

const upperWordDomain uint64 = 1 << 32

// The oracle addresses every draw directly using wide integers. Masking each
// wide product reproduces modulo 2^64 without relying on Go uint64 overflow.
func maskOracle(seed, draw, threshold uint64) byte {
	mask := new(big.Int).SetUint64(math.MaxUint64)
	state := new(big.Int).SetUint64(draw)
	state.Add(state, big.NewInt(1))
	state.Mul(state, new(big.Int).SetUint64(0x9e3779b97f4a7c15))
	state.Add(state, new(big.Int).SetUint64(seed)).And(state, mask)
	shifted := new(big.Int).Rsh(new(big.Int).Set(state), 30)
	state.Xor(state, shifted).Mul(state, new(big.Int).SetUint64(0xbf58476d1ce4e5b9)).And(state, mask)
	shifted.Rsh(shifted.Set(state), 27)
	state.Xor(state, shifted).Mul(state, new(big.Int).SetUint64(0x94d049bb133111eb)).And(state, mask)
	shifted.Rsh(shifted.Set(state), 31)
	state.Xor(state, shifted).Rsh(state, 32)
	if state.Uint64() < threshold {
		return 0
	}
	return 1
}

func TestDropoutMaskKnownAnswer(t *testing.T) {
	got := make([]byte, 16)
	want := []byte{1, 0, 0, 1, 0, 0, 0, 1, 0, 1, 0, 1, 1, 1, 1, 1}
	next, err := neuralframework.WriteDropoutMask(0, 0, upperWordDomain/2, got)
	if err != nil || next != uint64(len(got)) || !bytes.Equal(got, want) {
		t.Fatalf("known vector: %v, %d, %v", got, next, err)
	}
	for _, test := range []struct {
		threshold uint64
		want      byte
	}{
		{0, 1}, {0xe220a839, 1}, {0xe220a83a, 0}, {upperWordDomain, 0},
	} {
		next, err := neuralframework.WriteDropoutMask(0, 0, test.threshold, got[:1])
		if err != nil || next != 1 || got[0] != test.want {
			t.Fatalf("threshold %#x: %d, %d, %v", test.threshold, got[0], next, err)
		}
	}
}

func TestDropoutMaskCursorRefusals(t *testing.T) {
	for _, threshold := range []uint64{0, upperWordDomain} {
		mask := []byte{255, 255}
		first := uint64(math.MaxUint64 - 2)
		next, err := neuralframework.WriteDropoutMask(1, first, threshold, mask)
		want := maskOracle(1, first, threshold)
		if err != nil || next != math.MaxUint64 || !bytes.Equal(mask, []byte{want, want}) {
			t.Fatalf("last representable cursor: %v, %d, %v", mask, next, err)
		}
		next, err = neuralframework.WriteDropoutMask(1, math.MaxUint64, threshold, nil)
		if err != nil || next != math.MaxUint64 {
			t.Fatalf("nil mask at terminal cursor: %d, %v", next, err)
		}
	}
	for _, test := range []struct {
		first, threshold uint64
		err              error
	}{
		{math.MaxUint64 - 1, upperWordDomain / 2, neuralframework.ErrMaskCursorOverflow},
		{0, upperWordDomain + 1, neuralframework.ErrMaskThreshold},
		{math.MaxUint64, upperWordDomain + 1, neuralframework.ErrMaskThreshold},
	} {
		before := []byte{0xff, 0x7f, 0x4, 0xae}
		got := append([]byte(nil), before...)
		next, err := neuralframework.WriteDropoutMask(9, test.first, test.threshold, got[1:3])
		if next != test.first || !errors.Is(err, test.err) || !bytes.Equal(got, before) {
			t.Fatalf("refusal modified cursor or storage: %v, %d, %v", got, next, err)
		}
	}
	next, err := neuralframework.WriteDropoutMask(0, 4, upperWordDomain+1, nil)
	if next != 4 || !errors.Is(err, neuralframework.ErrMaskThreshold) {
		t.Fatalf("invalid threshold on nil: %d, %v", next, err)
	}
	if neuralframework.ErrMaskCursorOverflow.Error() == neuralframework.ErrMaskThreshold.Error() {
		t.Fatal("refusal messages must identify distinct errors")
	}
}

func compareMaskCase(t *testing.T, seed, first, threshold uint64, count, cut int) {
	t.Helper()
	guarded := bytes.Repeat([]byte{0xA5}, count+2)
	got := guarded[1 : count+1]
	next, err := neuralframework.WriteDropoutMask(seed, first, threshold, got)
	var refusal error
	if threshold > upperWordDomain {
		refusal = neuralframework.ErrMaskThreshold
	} else if first > math.MaxUint64-uint64(count) {
		refusal = neuralframework.ErrMaskCursorOverflow
	}
	if refusal != nil {
		if next != first || !errors.Is(err, refusal) ||
			!bytes.Equal(guarded, bytes.Repeat([]byte{0xA5}, count+2)) {
			t.Fatalf("expected atomic refusal %v at %d: %d, %v, %v", refusal, first, next, err, guarded)
		}
		return
	}
	if err != nil || next != first+uint64(count) {
		t.Fatalf("valid request: next=%d, err=%v", next, err)
	}
	if guarded[0] != 0xA5 || guarded[count+1] != 0xA5 {
		t.Fatal("mask wrote beyond its subslice")
	}
	for index, actual := range got {
		if actual != maskOracle(seed, first+uint64(index), threshold) {
			t.Fatalf("oracle mismatch at draw %d", first+uint64(index))
		}
	}
	chunks := make([]byte, count)
	cutCursor, err := neuralframework.WriteDropoutMask(seed, first, threshold, chunks[:cut])
	if err != nil || cutCursor != first+uint64(cut) {
		t.Fatalf("first partition: %d, %v", cutCursor, err)
	}
	finalCursor, err := neuralframework.WriteDropoutMask(seed, cutCursor, threshold, chunks[cut:])
	if err != nil || finalCursor != next || !bytes.Equal(got, chunks) {
		t.Fatalf("partitioned mask differs: %d, %v", finalCursor, err)
	}
}

func TestDropoutMaskGeneratedIntervals(t *testing.T) {
	random := rand.New(rand.NewSource(70831))
	for i := 0; i < 512; i++ {
		count := random.Intn(129)
		first := random.Uint64()
		if i%4 == 0 {
			first = uint64(math.MaxUint64) - uint64(count)
		}
		compareMaskCase(t, random.Uint64(), first, random.Uint64()%(upperWordDomain+1),
			count, random.Intn(count+1))
	}
}

func FuzzWriteDropoutMask(f *testing.F) {
	f.Add(uint64(0), uint64(0), uint64(0xe220a839), uint8(16), uint8(0))
	f.Add(uint64(8), uint64(math.MaxUint64-8), upperWordDomain, uint8(8), uint8(0))
	f.Add(uint64(8), uint64(math.MaxUint64), upperWordDomain+1, uint8(8), uint8(1))
	f.Add(uint64(0x721c322b1053a8b7), uint64(3_870_720), uint64(1<<29), uint8(100), uint8(4))
	f.Fuzz(func(t *testing.T, seed, first, threshold uint64, rawCount, mode uint8) {
		count := int(rawCount) % 129
		if mode&1 == 0 {
			threshold %= upperWordDomain + 1
		}
		if mode&2 != 0 {
			first = uint64(math.MaxUint64) - uint64(mode>>2)
		}
		compareMaskCase(t, seed, first, threshold, count, int(mode>>2)%(count+1))
	})
}
