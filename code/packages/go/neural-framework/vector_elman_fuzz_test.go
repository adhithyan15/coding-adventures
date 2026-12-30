package neuralframework_test

import (
	"bytes"
	"errors"
	"math"
	"reflect"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func FuzzVectorElmanCheckpoint(f *testing.F) {
	golden := elmanGolden(f)
	f.Add(golden)
	f.Add(golden[:17])
	f.Add(append(elmanGolden(f), 9))
	badVersion := elmanGolden(f)
	badVersion[8]++
	f.Add(badVersion)
	badBias := elmanGolden(f)
	copy(badBias[len(badBias)-8:], []byte{0, 0, 0, 0, 0, 0, 0xf0, 0x7f})
	f.Add(badBias)
	f.Fuzz(func(t *testing.T, input []byte) {
		parsed, parseErr := nn.ParseVectorElmanCheckpoint(input)
		streamed, streamErr := nn.ReadVectorElmanCheckpoint(bytes.NewReader(input))
		if parseErr != nil {
			if parsed != nil || streamed != nil || !errors.Is(parseErr, nn.ErrVectorElmanCheckpoint) ||
				!errors.Is(streamErr, nn.ErrVectorElmanCheckpoint) {
				t.Fatalf("malformed record: parse %v, read %v", parseErr, streamErr)
			}
			return
		}
		if streamErr != nil || !bytes.Equal(elmanMarshal(t, streamed), input) ||
			!bytes.Equal(elmanMarshal(t, parsed), input) || parsed.Step() > nn.MaxStep {
			t.Fatalf("valid record did not round-trip: read %v, step %d", streamErr, parsed.Step())
		}
	})
}

func FuzzVectorElmanTrainStep(f *testing.F) {
	for mode := byte(0); mode < 5; mode++ {
		f.Add(mode, math.Float64bits(0.35))
		f.Add(mode, math.Float64bits(math.Inf(1)))
	}
	f.Add(byte(0), math.Float64bits(math.MaxFloat64))
	f.Add(byte(3), math.Float64bits(0))
	f.Fuzz(func(t *testing.T, mode byte, bits uint64) {
		p := nn.VectorElmanParameters{
			InputWeights: []float64{.4, -.25}, RecurrentWeights: nn.Grid{{.10, -.07}, {.08, .22}},
			Biases: []float64{.07, -.04},
		}
		model, err := nn.NewVectorElman(3, p)
		if err != nil {
			t.Fatal(err)
		}
		original := elmanMarshal(t, model)
		inputs, initial, target, rate := []float64{.25, -1, .7}, []float64{0, .3}, []float64{.6, -.3}, .1
		value := math.Float64frombits(bits)
		switch mode % 5 {
		case 0:
			inputs[1] = value
		case 1:
			initial[1] = value
		case 2:
			target[1] = value
		case 3:
			rate = value
		case 4:
			inputs = inputs[:2]
		}
		candidate, report, err := model.TrainStep(inputs, initial, target, rate)
		if !bytes.Equal(original, elmanMarshal(t, model)) {
			t.Fatal("attempt changed the original model")
		}
		if err != nil {
			requireElmanRefusal(t, candidate, report, err, nn.ErrVectorElman)
			return
		}
		expected, err := model.Gradients(inputs, initial, target)
		if err != nil || !reflect.DeepEqual(expected, report) || candidate.Step() != 1 {
			t.Fatalf("accepted inconsistent update; error %v", err)
		}
		if _, err := candidate.Gradients(inputs, initial, target); err != nil {
			t.Fatalf("accepted update could not re-evaluate gradients: %v", err)
		}
		restore, err := nn.ParseVectorElmanCheckpoint(elmanMarshal(t, candidate))
		if err != nil || !bytes.Equal(elmanMarshal(t, candidate), elmanMarshal(t, restore)) {
			t.Fatalf("successful update produced invalid checkpoint: %v", err)
		}
	})
}
