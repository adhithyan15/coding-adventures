package neuralframework_test

import (
	"errors"
	"math"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func FuzzMixAttentionValues(f *testing.F) {
	f.Add(byte(1), byte(2), byte(3), byte(0), []byte{2, 7, 255, 31, 3})
	f.Add(byte(2), byte(4), byte(0), byte(1), []byte{32, 1})
	f.Add(byte(5), byte(2), byte(3), byte(2), []byte{0})
	f.Add(byte(1), byte(2), byte(1), byte(3), []byte{255, 127, 32})
	f.Add(byte(1), byte(2), byte(3), byte(4), []byte{32})
	f.Add(byte(0), byte(1), byte(0), byte(5), []byte{})
	f.Fuzz(func(t *testing.T, queries, keys, width, mutation byte, source []byte) {
		if len(source) > 128 {
			return
		}
		q, k, d := 1+int(queries)%7, 1+int(keys)%7, 1+int(width)%7
		cursor := 0
		load := func(rows, columns int) nn.Grid {
			grid := mixTestGrid(rows, columns)
			for _, row := range grid {
				for j := range row {
					if len(source) != 0 {
						row[j] = float64(int8(source[cursor%len(source)])) / 32
						cursor++
					}
				}
			}
			return grid
		}
		weights, values, upstream := load(q, k), load(k, d), load(q, d)
		forwardOK, backwardOK := true, true
		switch mutation % 6 {
		case 1:
			values[k-1] = nil
			forwardOK, backwardOK = false, false
		case 2:
			upstream = upstream[:q-1]
			backwardOK = false
		case 3:
			weights[q-1][k-1] = math.NaN()
			forwardOK, backwardOK = false, false
		case 4:
			upstream[q-1][d-1] = math.Inf(-1)
			backwardOK = false
		case 5:
			weights[q-1] = append(weights[q-1], 0)
			forwardOK, backwardOK = false, false
		}
		context, err := nn.MixAttentionValues(weights, values)
		if forwardOK {
			if err != nil {
				t.Fatal(err)
			}
			checkMixGrid(t, context, mixReference(weights, values), 1e-14)
		} else if context != nil || !errors.Is(err, nn.ErrMixAttentionValues) {
			t.Fatal("invalid mix input returned context")
		}
		gradient, err := nn.MixAttentionValuesBackward(weights, values, upstream)
		if !backwardOK {
			if gradient.Weights != nil || gradient.Values != nil || !errors.Is(err, nn.ErrMixAttentionValues) {
				t.Fatal("invalid adjoint input returned a gradient")
			}
			return
		}
		if err != nil {
			t.Fatal(err)
		}
		// Contract each adjoint coordinate independently from the main loop.
		wantWeights, wantValues := mixTestGrid(q, k), mixTestGrid(k, d)
		for j, row := range values {
			for i := range weights {
				for feature := len(row) - 1; feature >= 0; feature-- {
					wantWeights[i][j] += upstream[i][feature] * row[feature]
				}
			}
			for feature := range row {
				for i := len(weights) - 1; i >= 0; i-- {
					wantValues[j][feature] += weights[i][j] * upstream[i][feature]
				}
			}
		}
		checkMixGrid(t, gradient.Weights, wantWeights, 1e-14)
		checkMixGrid(t, gradient.Values, wantValues, 1e-14)
	})
}
