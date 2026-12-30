package neuralframework

import (
	"encoding/binary"
	"errors"
	"math"
	"testing"
)

func FuzzResidualLayerNormRow(f *testing.F) {
	f.Add([]byte{7, 1, 32, 98, 4, 255, 37, 89})
	f.Add([]byte{1, 0})
	f.Add([]byte{4, 1, 255, 0, 127, 2, 128, 58, 2})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) < 3 {
			return
		}
		n := int(data[0])%13 + 1
		eps := float64(data[1]) / 32
		var rows [5][]float64
		for lane := range rows {
			rows[lane] = make([]float64, n)
			for i := range rows[lane] {
				offset := 2 + i + lane*n
				var bytes [8]byte
				for j := range bytes {
					bytes[j] = data[(offset+j)%len(data)]
				}
				value := float64(int8(bytes[0])) / 16
				if bytes[1]&3 == 0 {
					value = math.Float64frombits(binary.LittleEndian.Uint64(bytes[:]))
				}
				rows[lane][i] = value
			}
		}
		result, err := ResidualLayerNormRow(rows[0], rows[1], rows[2], rows[3], eps)
		if err != nil {
			if !errors.Is(err, ErrResidualLayerNorm) || result.Values() != nil {
				t.Fatalf("partial forward result, err=%v", err)
			}
			return
		}
		output := result.Values()
		if len(output) != n {
			t.Fatal("invalid width")
		}
		for _, value := range output {
			if !finite(value) {
				t.Fatal("nonfinite output")
			}
		}
		output[0] = math.NaN()
		if !finite(result.Values()[0]) {
			t.Fatal("result aliases public output")
		}

		adjoint, err := ResidualLayerNormRowBackward(result, rows[4])
		if err != nil {
			if !errors.Is(err, ErrResidualLayerNorm) || adjoint.Residual != nil ||
				adjoint.Branch != nil || adjoint.Gamma != nil || adjoint.Beta != nil {
				t.Fatalf("partial backward result, err=%v", err)
			}
			return
		}
		for i, dx := range adjoint.Residual {
			if !finite(dx) || !finite(adjoint.Gamma[i]) ||
				math.Float64bits(dx) != math.Float64bits(adjoint.Branch[i]) ||
				math.Float64bits(adjoint.Beta[i]) != math.Float64bits(rows[4][i]) {
				t.Fatal("bad adjoint")
			}
		}
	})
}
