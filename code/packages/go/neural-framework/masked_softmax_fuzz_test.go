package neuralframework_test

import (
	"errors"
	"math"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func FuzzMaskedSoftmaxRow(f *testing.F) {
	f.Add([]byte{0, 253, 16}, []byte{1, 0, 1}, []byte{12, 34, 56})
	f.Add([]byte{1, 2, 3}, []byte{0, 0, 0}, []byte{0, 0, 0})
	f.Add([]byte{1, 2}, []byte{0, 0}, []byte{255, 0})
	f.Add([]byte{1, 2}, []byte{0, 1}, []byte{3, 4})
	f.Add([]byte{0, 1}, []byte{0}, []byte{0, 1})
	f.Add([]byte{}, []byte{}, []byte{})
	f.Fuzz(func(t *testing.T, scoreBytes, rawMask, derivativeBytes []byte) {
		if len(scoreBytes) > 32 || len(rawMask) > 32 || len(derivativeBytes) > 32 {
			return
		}
		decode := func(raw []byte) ([]float64, bool) {
			row := make([]float64, len(raw))
			valid := true
			for i, encoded := range raw {
				switch encoded {
				case 253:
					row[i] = math.Inf(-1)
				case 254:
					row[i] = math.Inf(1)
				case 255:
					row[i] = math.NaN()
				default:
					row[i] = float64(int8(encoded)) / 32
				}
				valid = valid && encoded < 253
			}
			return row, valid
		}
		scores, validScores := decode(scoreBytes)
		upstream, validUpstream := decode(derivativeBytes)
		mask := make([]bool, len(rawMask))
		for i, value := range rawMask {
			mask[i] = value%2 == 1
		}
		result, err := nn.MaskedSoftmaxRow(scores, mask)
		if !validScores || len(scores) == 0 || len(scores) != len(mask) {
			if !errors.Is(err, nn.ErrMaskedSoftmaxRow) || result.Probabilities() != nil {
				t.Fatal("invalid forward returned a probability row")
			}
			return
		}
		if err != nil {
			t.Fatal(err)
		}
		p := result.Probabilities()
		want := softmaxDirect(scores, mask)
		checkSoftmaxRow(t, p, want, 3e-15)
		checkMaskedZeros(t, p, mask)
		gradient, err := nn.MaskedSoftmaxRowBackward(result, upstream)
		if !validUpstream || len(upstream) != len(mask) {
			if gradient != nil || !errors.Is(err, nn.ErrMaskedSoftmaxRow) {
				t.Fatal("invalid backward returned a gradient")
			}
			return
		}
		if err != nil {
			t.Fatal(err)
		}
		checkSoftmaxRow(t, gradient, softmaxPairwise(want, upstream), 1e-14)
		checkMaskedZeros(t, gradient, mask)
	})
}
