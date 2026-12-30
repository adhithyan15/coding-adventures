package neuralframework

import (
	"encoding/binary"
	"errors"
	"math"
	"testing"
)

func FuzzCrossEntropyLogitsRow(f *testing.F) {
	f.Add([]byte{3, 1, 0, 1, 128, 255, 3, 77})
	f.Add([]byte{0, 0, 1})
	f.Add([]byte{17, 99, 255, 255, 255})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) < 3 {
			return
		}
		n := int(data[0]) % 17
		target := int(data[1])%(n+2) - 1
		logits := make([]float64, n)
		for i := range logits {
			var raw [8]byte
			for j := range raw {
				raw[j] = data[(i+j+2)%len(data)]
			}
			if raw[0]&3 == 0 {
				logits[i] = math.Float64frombits(binary.LittleEndian.Uint64(raw[:]))
			} else {
				logits[i] = float64(int8(raw[0])) / 4
			}
		}
		loss, grad, err := CrossEntropyLogitsRow(logits, target)
		if err != nil {
			if !errors.Is(err, ErrCrossEntropyLogits) || grad != nil || loss != 0 {
				t.Fatalf("partial failure %g %v %v", loss, grad, err)
			}
			return
		}
		if len(grad) != n || !finite(loss) || loss < 0 || target < 0 || target >= n {
			t.Fatal("invalid success")
		}
		var sum float64
		for i, dx := range grad {
			if !finite(dx) || math.Abs(dx) > 1 || (i == target && dx > 0) || (i != target && dx < 0) {
				t.Fatalf("invalid derivative %v", grad)
			}
			sum += dx
		}
		if math.Abs(sum) > 1e-13 {
			t.Fatalf("gradient sum %g", sum)
		}
		before := math.Float64bits(logits[0])
		grad[0] = math.NaN()
		if math.Float64bits(logits[0]) != before {
			t.Fatal("aliased gradient")
		}
	})
}
