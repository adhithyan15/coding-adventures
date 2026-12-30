package neuralframework_test

import (
	"errors"
	"math"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func FuzzScaledDotProductLogits(f *testing.F) {
	f.Add(byte(2), byte(3), byte(2), byte(0), []byte{1, 2, 3, 8, 5, 12})
	f.Add(byte(1), byte(0), byte(1), byte(1), []byte{73, 128})
	f.Add(byte(3), byte(1), byte(1), byte(2), []byte{0})
	f.Add(byte(4), byte(2), byte(4), byte(3), []byte{127, 128, 0})
	f.Add(byte(0), byte(0), byte(0), byte(4), []byte{})
	f.Add(byte(5), byte(1), byte(1), byte(5), []byte{255})
	f.Fuzz(func(t *testing.T, queries, keys, depthByte, mutation byte, source []byte) {
		if len(source) > 128 {
			return
		}
		nq, nk, depth := 1+int(queries)%7, 1+int(keys)%7, 1+int(depthByte)%7
		cursor := 0
		load := func(rows, columns int) nn.Grid {
			grid := attentionGrid(rows, columns)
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
		query, key, upstream := load(nq, depth), load(nk, depth), load(nq, nk)
		forwardOK, backwardOK := true, true
		switch mutation % 6 {
		case 1:
			key[nk-1] = nil
			forwardOK, backwardOK = false, false
		case 2:
			upstream = upstream[:nq-1]
			backwardOK = false
		case 3:
			query[nq-1][depth-1] = math.NaN()
			forwardOK, backwardOK = false, false
		case 4:
			upstream[nq-1][nk-1] = math.Inf(-1)
			backwardOK = false
		case 5:
			query[nq-1] = append(query[nq-1], 0)
			forwardOK, backwardOK = false, false
		}
		logits, err := nn.ScaledDotProductLogits(query, key)
		if forwardOK {
			if err != nil {
				t.Fatal(err)
			}
			checkAttentionGrid(t, logits, attentionReference(query, key), 2e-14)
		} else if logits != nil || !errors.Is(err, nn.ErrScaledDotProductLogits) {
			t.Fatal("malformed score inputs returned data")
		}
		result, err := nn.ScaledDotProductLogitsBackward(query, key, upstream)
		if !backwardOK {
			if result.Query != nil || result.Key != nil || !errors.Is(err, nn.ErrScaledDotProductLogits) {
				t.Fatal("malformed adjoint inputs returned data")
			}
			return
		}
		if err != nil {
			t.Fatal(err)
		}
		// Accumulate each feature's independent auxiliary dot product before
		// dividing rather than pre-scaling every score derivative.
		wantQuery, wantKey := attentionGrid(nq, depth), attentionGrid(nk, depth)
		denominator := math.Sqrt(float64(depth))
		for feature := 0; feature < depth; feature++ {
			for i := range query {
				for j, row := range key {
					wantQuery[i][feature] += upstream[i][j] * row[feature]
				}
				wantQuery[i][feature] /= denominator
			}
			for j := range key {
				for i, row := range query {
					wantKey[j][feature] += upstream[i][j] * row[feature]
				}
				wantKey[j][feature] /= denominator
			}
		}
		checkAttentionGrid(t, result.Query, wantQuery, 3e-14)
		checkAttentionGrid(t, result.Key, wantKey, 3e-14)
	})
}
