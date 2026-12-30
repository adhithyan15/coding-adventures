package neuralframework

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"math"
	"reflect"
	"testing"
)

func gruCanonicalCheckpoint() []byte {
	// Three gates, each with one input, one recurrent weight, and one
	// bias. Write the bytes explicitly to pin ordering and endianness.
	data, err := hex.DecodeString(
		"4e475255564543300100030001000000" +
			"00000000000000800100000000000000000000000000f83f" +
			"00000000000000c00000000000000040000000000000f0bf" +
			"000000000000e03f01000000000000800000000000000000",
	)
	if err != nil {
		panic(err)
	}
	return data
}

func TestGRUCheckpointCanonicalWordsAndOwnership(t *testing.T) {
	params := GRUParameters{
		Reset:     GRUGate{[]float64{math.Copysign(0, -1)}, []float64{math.SmallestNonzeroFloat64}, []float64{1.5}},
		Update:    GRUGate{[]float64{-2}, []float64{2}, []float64{-1}},
		Candidate: GRUGate{[]float64{.5}, []float64{-math.SmallestNonzeroFloat64}, []float64{0}},
	}
	model, err := NewGRU(3, params)
	if err != nil {
		t.Fatal(err)
	}
	want := gruCanonicalCheckpoint()
	payload, err := model.MarshalBinary()
	if err != nil || !bytes.Equal(payload, want) {
		t.Fatalf("marshal result %x error %v", payload, err)
	}
	loaded, err := ParseGRUCheckpoint(payload)
	if err != nil {
		t.Fatal(err)
	}
	for i := range payload {
		payload[i] = 0xff
	}
	p, err := loaded.MarshalBinary()
	if err != nil || !bytes.Equal(p, want) {
		t.Fatalf("record input aliases model: %x error %v", p, err)
	}
	p[16] = 0xfe
	again, err := loaded.MarshalBinary()
	if err != nil || !bytes.Equal(again, want) {
		t.Fatalf("record result aliases model: %x error %v", again, err)
	}
	for j, group := range gruParts(loaded.Parameters()) {
		for i, value := range group {
			if math.Float64bits(value) != math.Float64bits(gruParts(params)[j][i]) {
				t.Fatalf("wrong parameter bits at block %d word %d", j, i)
			}
		}
	}
	if _, err := loaded.Predict([]float64{1, 0, -1}); err != nil {
		t.Fatalf("checkpoint lost sequence length: %v", err)
	}
	for _, absent := range []*GRU{nil, {}} {
		if b, err := absent.MarshalBinary(); b != nil || !errors.Is(err, ErrGRUCheckpoint) {
			t.Fatal("absent model produced a checkpoint")
		}
	}
}

func TestGRUCheckpointPreflightAndZeroAllocations(t *testing.T) {
	original := gruCanonicalCheckpoint()
	changedByte := func(offset int, value byte) []byte {
		out := append([]byte(nil), original...)
		out[offset] = value
		return out
	}
	lastValue := func(value float64) []byte {
		out := append([]byte(nil), original...)
		binary.LittleEndian.PutUint64(out[len(out)-8:], math.Float64bits(value))
		return out
	}
	inputs := map[string][]byte{
		"empty": nil, "short header": original[:15], "short payload": original[:len(original)-1],
		"trailing":                               append(append([]byte(nil), original...), 0),
		"oversized":                              make([]byte, 1937),
		"magic":                                  changedByte(7, 255),
		"unsupported revision":                   changedByte(8, 2),
		"revision high byte":                     changedByte(9, 1),
		"steps zero":                             changedByte(10, 0),
		"steps out of range":                     changedByte(10, 17),
		"steps high byte":                        changedByte(11, 1),
		"width zero":                             changedByte(12, 0),
		"width too large":                        changedByte(12, 9),
		"width high byte":                        changedByte(13, 1),
		"valid dimensions but wrong body length": changedByte(12, 2),
		"reserved first byte":                    changedByte(14, 1),
		"reserved last byte":                     changedByte(15, 1),
		"nan coefficient":                        lastValue(math.NaN()),
		"infinite coefficient":                   lastValue(math.Inf(1)),
		"out-of-range coefficient":               lastValue(math.Nextafter(-2, -3)),
	}
	for name, data := range inputs {
		t.Run(name, func(t *testing.T) {
			check := func() {
				if m, err := ParseGRUCheckpoint(data); m != nil || !errors.Is(err, ErrGRUCheckpoint) {
					t.Fatalf("accepted invalid checkpoint %q", name)
				}
			}
			check()
			if got := testing.AllocsPerRun(40, check); got != 0 {
				t.Fatalf("invalid checkpoint allocated %.2f times per parse", got)
			}
		})
	}
}

func TestGRUCheckpointMaximumSize(t *testing.T) {
	newGate := func() GRUGate {
		return GRUGate{make([]float64, 8), make([]float64, 64), make([]float64, 8)}
	}
	p := GRUParameters{newGate(), newGate(), newGate()}
	for group, w := range gruParts(p) {
		for i := range w {
			w[i] = float64((group+i)%17-8) / 4
		}
	}
	net, err := NewGRU(16, p)
	if err != nil {
		t.Fatal(err)
	}
	wire, err := net.MarshalBinary()
	if err != nil || len(wire) != 1936 {
		t.Fatalf("maximal checkpoint: got %d bytes, error %v", len(wire), err)
	}
	loaded, err := ParseGRUCheckpoint(wire)
	if err != nil || !reflect.DeepEqual(loaded.Parameters(), p) {
		t.Fatalf("maximal checkpoint lost parameters: %v", err)
	}
	if m, err := ParseGRUCheckpoint(append(wire, 0)); m != nil || !errors.Is(err, ErrGRUCheckpoint) {
		t.Fatalf("accepted counterpart with trailing byte: %v", err)
	}
}

func TestGRUCheckpointResumeMatchesUninterruptedTraining(t *testing.T) {
	first, err := NewGRU(3, gruFixture())
	if err != nil {
		t.Fatal(err)
	}
	continuous, resumed := first, first
	inputs := [][]float64{{.1, 1, -.7}, {-1.8, .8, .3}, {.2, 1.4, .1}, {0, .8, -.4}}
	targets := [][]float64{{.4, .6}, {.1, -.4}, {-.6, -.2}, {.29, -.9}}
	rates := []float64{.01, .09, .03, .016}
	for i := range inputs {
		if i == 2 {
			wire, err := resumed.MarshalBinary()
			if err != nil {
				t.Fatal(err)
			}
			resumed, err = ParseGRUCheckpoint(wire)
			if err != nil {
				t.Fatal(err)
			}
		}
		advance := func(net *GRU) (*GRU, GRUGradient, Grid, []byte) {
			next, grad, err := net.SGD(inputs[i], targets[i], rates[i])
			if err != nil {
				t.Fatal(err)
			}
			states, err := next.Predict(inputs[i])
			if err != nil {
				t.Fatal(err)
			}
			data, err := next.MarshalBinary()
			if err != nil {
				t.Fatal(err)
			}
			return next, grad, states, data
		}
		nextA, gradA, statesA, bytesA := advance(continuous)
		nextB, gradB, statesB, bytesB := advance(resumed)
		if !bytes.Equal(bytesA, bytesB) || !reflect.DeepEqual(gradA, gradB) ||
			!reflect.DeepEqual(statesA, statesB) {
			t.Fatalf("resumed update disagrees at step %d", i)
		}
		continuous, resumed = nextA, nextB
	}
}

func FuzzGRUCheckpoint(f *testing.F) {
	f.Add([]byte(nil))
	f.Add(gruCanonicalCheckpoint())
	f.Add(gruCanonicalCheckpoint()[:15])
	f.Fuzz(func(t *testing.T, data []byte) {
		m, err := ParseGRUCheckpoint(data)
		if err != nil {
			if m != nil || !errors.Is(err, ErrGRUCheckpoint) {
				t.Fatalf("noncanonical rejection: %v", err)
			}
			return
		}
		wire, err := m.MarshalBinary()
		if err != nil || !bytes.Equal(wire, data) {
			t.Fatal("accepted checkpoint does not round trip byte-for-byte")
		}
	})
}
