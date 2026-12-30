package neuralframework

import (
	"encoding/json"
	"errors"
	"math"
	"math/rand"
	"os"
	"reflect"
	"testing"
)

func TestCrossEntropyLogitsNN15(t *testing.T) {
	var fixture struct {
		Vocabulary []string
		Tolerance  float64 `json:"absolute_tolerance"`
		Expected   struct {
			Mean float64 `json:"mean_loss"`
			Rows []struct {
				Target   string `json:"target_token"`
				Logits   []float64
				Loss     float64
				Gradient []float64 `json:"logit_gradients"`
			}
		}
	}
	raw, err := os.ReadFile("../../../specs/fixtures/tiny-decoder-training-v1/labs/00-two-position-next-token-step.json")
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(raw, &fixture); err != nil {
		t.Fatal(err)
	}
	count := len(fixture.Expected.Rows)
	if count != 2 {
		t.Fatalf("fixture rows %d", count)
	}
	var mean float64
	for _, row := range fixture.Expected.Rows {
		target := -1
		for j, token := range fixture.Vocabulary {
			if row.Target == token {
				target = j
			}
		}
		loss, gradient, err := CrossEntropyLogitsRow(row.Logits, target)
		if err != nil || math.Abs(loss-row.Loss) > fixture.Tolerance || len(gradient) != len(row.Gradient) {
			t.Fatalf("fixture loss %g, adjoint %v, err %v", loss, gradient, err)
		}
		mean += loss / float64(count)
		for i, value := range gradient {
			if math.Abs(value/float64(count)-row.Gradient[i]) > fixture.Tolerance {
				t.Fatal(gradient)
			}
		}
	}
	if math.Abs(mean-fixture.Expected.Mean) > fixture.Tolerance {
		t.Fatal(mean)
	}
}

func TestCrossEntropyLogitsStableAndOwned(t *testing.T) {
	loss, gradient, err := CrossEntropyLogitsRow([]float64{0, -50}, 0)
	tail := math.Exp(-50)
	if err != nil || loss != math.Log1p(tail) || !reflect.DeepEqual(gradient, []float64{-tail, tail}) {
		t.Fatalf("lost representable tail: %g %v %v", loss, gradient, err)
	}
	loss, gradient, err = CrossEntropyLogitsRow([]float64{0, -1000}, 1)
	if err != nil || loss != 1000 || !reflect.DeepEqual(gradient, []float64{1, -1}) {
		t.Fatalf("underflowed target: %g %v %v", loss, gradient, err)
	}
	loss, gradient, err = CrossEntropyLogitsRow([]float64{math.MaxFloat64, -math.MaxFloat64}, 0)
	if err != nil || math.Float64bits(loss) != 0 || math.Float64bits(gradient[0]) != 0 || math.Float64bits(gradient[1]) != 0 {
		t.Fatalf("off-target underflow: %g %v %v", loss, gradient, err)
	}
	loss, gradient, err = CrossEntropyLogitsRow([]float64{math.MaxFloat64}, 0)
	if err != nil || math.Float64bits(loss) != 0 || math.Float64bits(gradient[0]) != 0 {
		t.Fatal("singleton")
	}
	base := math.Ldexp(1, 52)
	a, b, err := CrossEntropyLogitsRow([]float64{0, 1, 2}, 1)
	c, d, next := CrossEntropyLogitsRow([]float64{base, base + 1, base + 2}, 1)
	if err != nil || next != nil || a != c || !reflect.DeepEqual(b, d) {
		t.Fatal("lost shift invariance")
	}
	logits := []float64{0, 1}
	_, gradient, err = CrossEntropyLogitsRow(logits, 1)
	if err != nil {
		t.Fatal(err)
	}
	gradient[0] = math.NaN()
	if logits[0] != 0 {
		t.Fatal("gradient aliases input")
	}
}

func TestCrossEntropyLogitsPropertyAndFailures(t *testing.T) {
	rng := rand.New(rand.NewSource(124915))
	var worst float64
	for trial := 0; trial < 256; trial++ {
		n := trial%11 + 1
		target := trial % n
		logits := make([]float64, n)
		for i := range logits {
			logits[i] = 6*rng.Float64() - 3
		}
		oracle := func() float64 {
			var sum float64
			for _, score := range logits {
				sum += math.Exp(score)
			}
			return math.Log(sum) - logits[target]
		}
		loss, gradient, err := CrossEntropyLogitsRow(logits, target)
		if err != nil || math.Abs(loss-oracle()) > 2e-14 {
			t.Fatalf("loss=%g oracle=%g err=%v", loss, oracle(), err)
		}
		const step = 1e-5
		for i, before := range logits {
			logits[i] = before + step
			plus := oracle()
			logits[i] = before - step
			minus := oracle()
			logits[i] = before
			worst = math.Max(worst, math.Abs(gradient[i]-(plus-minus)/(2*step)))
		}
	}
	if worst > 2e-9 {
		t.Fatal(worst)
	}
	t.Logf("256 rows checked against independent numerical gradients, max abs err %g", worst)
	for _, row := range [][]float64{nil, make([]float64, 257), {0, math.NaN()}, {0, math.Inf(1)}, {-math.MaxFloat64, math.MaxFloat64}} {
		loss, gradient, err := CrossEntropyLogitsRow(row, 0)
		if !errors.Is(err, ErrCrossEntropyLogits) || loss != 0 || gradient != nil {
			t.Fatalf("failure exposed %g %v %v", loss, gradient, err)
		}
	}
	for _, target := range []int{-1, 1, 1000} {
		loss, gradient, err := CrossEntropyLogitsRow([]float64{0}, target)
		if !errors.Is(err, ErrCrossEntropyLogits) || loss != 0 || gradient != nil {
			t.Fatal("invalid target accepted")
		}
	}
}
