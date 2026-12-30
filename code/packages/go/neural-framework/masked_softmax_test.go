package neuralframework_test

import (
	"errors"
	"math"
	"math/rand"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func checkSoftmaxRow(t *testing.T, got, want []float64, tolerance float64) {
	t.Helper()
	if len(got) != len(want) {
		t.Fatalf("want %d values, got %d", len(want), len(got))
	}
	for i, value := range got {
		if math.IsNaN(value) || math.IsInf(value, 0) || math.Abs(value-want[i]) > tolerance {
			t.Fatalf("column %d got %.17g, want %.17g", i, value, want[i])
		}
	}
}

func checkMaskedZeros(t *testing.T, values []float64, allowed []bool) {
	t.Helper()
	for i, ok := range allowed {
		if !ok && math.Float64bits(values[i]) != 0 {
			t.Fatalf("masked position %d bits %#x, want +0", i, math.Float64bits(values[i]))
		}
	}
}

func TestMaskedSoftmaxRowMaskAndNoOp(t *testing.T) {
	mask := []bool{true, false, true, false}
	scores := []float64{0, math.MaxFloat64, math.Log(3), -math.MaxFloat64}
	upstream := []float64{2, math.MaxFloat64, -2, -math.MaxFloat64}
	result, err := nn.MaskedSoftmaxRow(scores, mask)
	if err != nil {
		t.Fatal(err)
	}
	originalMask := append([]bool(nil), mask...)
	p := result.Probabilities()
	checkSoftmaxRow(t, p, []float64{0.25, 0, 0.75, 0}, 2e-16)
	checkMaskedZeros(t, p, mask)
	// Borrowed input buffers and returned copies cannot alter a forward tape.
	scores[0], mask[1], p[1] = 99, true, 123
	gradient, err := nn.MaskedSoftmaxRowBackward(result, upstream)
	if err != nil {
		t.Fatal(err)
	}
	checkSoftmaxRow(t, gradient, []float64{0.75, 0, -0.75, 0}, 3e-16)
	checkMaskedZeros(t, gradient, originalMask)
	gradient[0] = 99
	for _, invalid := range [][]float64{{0}, {2, math.NaN(), -2, 0}} {
		if bad, err := nn.MaskedSoftmaxRowBackward(result, invalid); bad != nil || !errors.Is(err, nn.ErrMaskedSoftmaxRow) {
			t.Fatalf("invalid backward returned data: %v %v", bad, err)
		}
	}
	gradient, err = nn.MaskedSoftmaxRowBackward(result, upstream)
	if err != nil || upstream[0] != 2 {
		t.Fatalf("backward could not be replayed: %v", err)
	}
	checkSoftmaxRow(t, gradient, []float64{0.75, 0, -0.75, 0}, 3e-16)
	noOp := []bool{false, false, false}
	allMasked, err := nn.MaskedSoftmaxRow([]float64{math.MaxFloat64, -1, -math.MaxFloat64}, noOp)
	if err != nil || len(allMasked.Probabilities()) != len(noOp) {
		t.Fatalf("fully masked row was refused: %v", err)
	}
	checkMaskedZeros(t, allMasked.Probabilities(), noOp)
	gradient, err = nn.MaskedSoftmaxRowBackward(allMasked, []float64{math.MaxFloat64, math.Copysign(0, -1), -math.MaxFloat64})
	if err != nil || len(gradient) != len(noOp) {
		t.Fatalf("fully masked backward was refused: %v", err)
	}
	checkMaskedZeros(t, gradient, noOp)
	for _, invalid := range [][]float64{{0}, {0, 0, math.Inf(1)}} {
		if gradient, err := nn.MaskedSoftmaxRowBackward(allMasked, invalid); gradient != nil || !errors.Is(err, nn.ErrMaskedSoftmaxRow) {
			t.Fatal("fully masked row bypassed backward admission")
		}
	}
}

func TestMaskedSoftmaxRowExtremes(t *testing.T) {
	large := math.MaxFloat64
	forward, err := nn.MaskedSoftmaxRow([]float64{large, -large, large}, []bool{true, true, false})
	if err != nil {
		t.Fatal(err)
	}
	checkSoftmaxRow(t, forward.Probabilities(), []float64{1, 0, 0}, 0)
	gradient, err := nn.MaskedSoftmaxRowBackward(forward, []float64{-large, large, large})
	if err != nil {
		t.Fatal(err)
	}
	checkMaskedZeros(t, gradient, []bool{false, false, false})
	for _, tc := range []struct {
		scores []float64
		first  float64
	}{
		{[]float64{0, 0}, 0.5},
		{[]float64{math.Log(3), 0}, 0.375},
	} {
		forward, err = nn.MaskedSoftmaxRow(tc.scores, []bool{true, true})
		if err != nil {
			t.Fatal(err)
		}
		gradient, err = nn.MaskedSoftmaxRowBackward(forward, []float64{large, -large})
		if err != nil || len(gradient) != 2 {
			t.Fatalf("representable extreme adjoint was refused: %v", err)
		}
		checkSoftmaxRow(t, []float64{gradient[0] / large, gradient[1] / large}, []float64{tc.first, -tc.first}, 3e-16)
		gradient, err = nn.MaskedSoftmaxRowBackward(forward, []float64{large, large})
		if err != nil || len(gradient) != 2 {
			t.Fatalf("constant extreme adjoint was refused: %v", err)
		}
		checkMaskedZeros(t, gradient, []bool{false, false})
	}
}

func TestMaskedSoftmaxRowValidation(t *testing.T) {
	for _, tc := range []struct {
		scores []float64
		mask   []bool
	}{
		{nil, nil},
		{[]float64{0}, nil},
		{[]float64{0}, []bool{true, false}},
		{[]float64{0, math.NaN()}, []bool{true, false}},
		{[]float64{math.Inf(-1)}, []bool{false}},
		{make([]float64, 65537), make([]bool, 65537)},
	} {
		result, err := nn.MaskedSoftmaxRow(tc.scores, tc.mask)
		if !errors.Is(err, nn.ErrMaskedSoftmaxRow) || result.Probabilities() != nil {
			t.Fatalf("invalid forward returned a result: %v", err)
		}
	}
	if result, err := nn.MaskedSoftmaxRowBackward(nn.MaskedSoftmaxRowResult{}, nil); result != nil || !errors.Is(err, nn.ErrMaskedSoftmaxRow) {
		t.Fatal("zero-value result was accepted")
	}
	const cap = 65536
	mask := make([]bool, cap)
	for i := range mask {
		mask[i] = true
	}
	result, err := nn.MaskedSoftmaxRow(make([]float64, cap), mask)
	if err != nil || len(result.Probabilities()) != cap {
		t.Fatalf("boundary width was refused: %v", err)
	}
	for _, p := range result.Probabilities() {
		if p != 1.0/cap {
			t.Fatalf("wrong uniform probability %.17g", p)
		}
	}
}

// In the bounded reference range the raw exponentials stay finite, so this
// computes the normalization without using the production max-shift algorithm.
func softmaxDirect(scores []float64, allowed []bool) []float64 {
	p := make([]float64, len(scores))
	sum := 0.0
	for i, score := range scores {
		if allowed[i] {
			p[i] = math.Exp(score)
			sum += p[i]
		}
	}
	if sum != 0 {
		for i := range p {
			p[i] /= sum
		}
	}
	return p
}

// Evaluate the explicit pairwise Jacobian rows instead of the weighted mean.
func softmaxPairwise(p, upstream []float64) []float64 {
	gradient := make([]float64, len(p))
	for i, left := range p {
		for j, right := range p {
			gradient[i] += left * right * (upstream[i] - upstream[j])
		}
	}
	return gradient
}

func TestMaskedSoftmaxRowReferenceProperties(t *testing.T) {
	random := rand.New(rand.NewSource(811))
	maxDrift, checked := 0.0, 0
	for trial := 0; trial < 256; trial++ {
		scores := make([]float64, 1+random.Intn(19))
		mask := make([]bool, len(scores))
		upstream := make([]float64, len(scores))
		for i := range scores {
			scores[i] = float64(random.Intn(65)-32) / 8
			mask[i] = random.Intn(3) > 0
			upstream[i] = 4*random.Float64() - 2
		}
		result, err := nn.MaskedSoftmaxRow(scores, mask)
		if err != nil {
			t.Fatal(err)
		}
		p := result.Probabilities()
		want := softmaxDirect(scores, mask)
		checkSoftmaxRow(t, p, want, 2e-15)
		checkMaskedZeros(t, p, mask)
		translated := make([]float64, len(scores))
		for i := range scores {
			translated[i] = scores[i] + 1024
		}
		shifted, err := nn.MaskedSoftmaxRow(translated, mask)
		if err != nil {
			t.Fatal(err)
		}
		checkSoftmaxRow(t, shifted.Probabilities(), p, 0)
		gradient, err := nn.MaskedSoftmaxRowBackward(result, upstream)
		if err != nil {
			t.Fatal(err)
		}
		checkSoftmaxRow(t, gradient, softmaxPairwise(want, upstream), 4e-15)
		checkMaskedZeros(t, gradient, mask)
		loss := func() float64 {
			total := 0.0
			for i, value := range softmaxDirect(scores, mask) {
				total += value * upstream[i]
			}
			return total
		}
		const h = 1e-6
		for i, score := range scores {
			scores[i] = score + h
			above := loss()
			scores[i] = score - h
			below := loss()
			scores[i] = score
			drift := math.Abs(gradient[i] - (above-below)/(2*h))
			if drift > 1e-8 || math.IsNaN(drift) {
				t.Fatalf("trial %d column %d adjoint drift %.9g", trial, i, drift)
			}
			checked++
			maxDrift = math.Max(maxDrift, drift)
		}
	}
	t.Logf("256 seeded rows, %d finite differences, maximum absolute error %.9g", checked, maxDrift)
}

func TestMaskedSoftmaxRowPreservesSaturatedTail(t *testing.T) {
	for _, tc := range []struct {
		gap, magnitude float64
	}{
		{-50, math.MaxFloat64},
		{-700, 1},
		{-740, math.MaxFloat64},
	} {
		result, err := nn.MaskedSoftmaxRow([]float64{0, tc.gap}, []bool{true, true})
		if err != nil {
			t.Fatal(err)
		}
		gradient, err := nn.MaskedSoftmaxRowBackward(result, []float64{tc.magnitude, -tc.magnitude})
		if err != nil || len(gradient) != 2 {
			t.Fatalf("representable saturated-tail gradient was refused: %v", err)
		}
		// The two-column analytic Jacobian has diagonal p0*p1 and off-diagonal
		// -p0*p1. Scale the probability before multiplying by the wide magnitude.
		exp := math.Exp(tc.gap)
		want := ((2 * exp) / ((1 + exp) * (1 + exp))) * tc.magnitude
		checkSoftmaxRow(t, []float64{gradient[0] / want, gradient[1] / want}, []float64{1, -1}, 2e-15)
	}
}

func TestMaskedSoftmaxRowPreservesCancellationTerms(t *testing.T) {
	large := math.MaxFloat64
	result, err := nn.MaskedSoftmaxRow([]float64{0, 0, 0, 0}, []bool{true, true, true, true})
	if err != nil {
		t.Fatal(err)
	}
	for _, tc := range []struct {
		upstream                         []float64
		indexWithZero, indexWithSmallOne int
	}{
		{[]float64{0, large, 1, -large}, 0, 2},
		{[]float64{large, 1, -large, 0}, 3, 1},
	} {
		gradient, err := nn.MaskedSoftmaxRowBackward(result, tc.upstream)
		if err != nil || len(gradient) != 4 {
			t.Fatalf("canceling extreme derivatives were refused: %v", err)
		}
		// Equal probabilities are 1/4 and the huge values cancel exactly.
		// The exact mean is 1/4, including the otherwise easy-to-lose 1.
		checkSoftmaxRow(t, []float64{gradient[tc.indexWithZero], gradient[tc.indexWithSmallOne]}, []float64{-0.0625, 0.1875}, 0)
	}
}

func TestMaskedSoftmaxRowPreservesThreeScaleCancellation(t *testing.T) {
	large, middle := math.MaxFloat64, math.Ldexp(1, 500)
	result, err := nn.MaskedSoftmaxRow(make([]float64, 8), []bool{true, true, true, true, true, true, true, true})
	if err != nil {
		t.Fatal(err)
	}
	gradient, err := nn.MaskedSoftmaxRowBackward(result, []float64{large, middle, 8, -middle, -large, 0, 0, 0})
	if err != nil || len(gradient) != 8 {
		t.Fatalf("three-scale derivative was refused: %v", err)
	}
	// Both opposite pairs cancel exactly. The remaining 8 gives mean 1.
	checkSoftmaxRow(t, []float64{gradient[2], gradient[5], gradient[6], gradient[7]}, []float64{0.875, -0.125, -0.125, -0.125}, 0)
}
