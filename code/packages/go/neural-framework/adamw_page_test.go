package neuralframework_test

import (
	"errors"
	"math"
	"math/rand"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func firstStep() neuralframework.AdamWStep {
	return neuralframework.AdamWStep{
		LearningRate: 0.125, WeightDecay: 0.5, Epsilon: 1,
		Beta1: 0.5, Beta2: 0.75, Beta1Power: 0.5, Beta2Power: 0.75,
	}
}

func samePage(left, right []neuralframework.AdamWCell) bool {
	if len(left) != len(right) {
		return false
	}
	for i, cell := range left {
		got := right[i]
		if math.Float32bits(cell.Weight) != math.Float32bits(got.Weight) ||
			math.Float32bits(cell.Mean) != math.Float32bits(got.Mean) ||
			math.Float32bits(cell.Variance) != math.Float32bits(got.Variance) {
			return false
		}
	}
	return true
}

func TestAdamWPageDyadicAnswerAndExplicitPowers(t *testing.T) {
	step := firstStep()
	page := []neuralframework.AdamWCell{{Weight: 2}}
	gradient := []float32{1}
	if err := neuralframework.ApplyAdamWPage(page, gradient, step); err != nil {
		t.Fatal(err)
	}
	want := neuralframework.AdamWCell{Weight: 1.8125, Mean: 0.5, Variance: 0.25}
	if page[0] != want || gradient[0] != 1 {
		t.Fatalf("got %+v and gradient %v, want %+v and gradient 1", page[0], gradient, want)
	}

	page[0] = neuralframework.AdamWCell{Weight: 2}
	step.Beta1Power = 0.25
	step.Beta2Power = 0.5625
	other := wideOracle(page[0], gradient[0], step)
	if err := neuralframework.ApplyAdamWPage(page, gradient, step); err != nil {
		t.Fatal(err)
	}
	if page[0] != other || page[0].Weight == want.Weight {
		t.Fatalf("the supplied powers did not set the bias correction: %+v", page[0])
	}
	if err := neuralframework.ApplyAdamWPage(nil, nil, step); err != nil {
		t.Fatalf("empty page: %v", err)
	}
}

func TestAdamWPageRefusalBeforeWriting(t *testing.T) {
	negativeZero := math.Float32frombits(0x80000000)
	baseline := []neuralframework.AdamWCell{
		{Weight: 2, Mean: negativeZero},
		{Weight: 1, Mean: -0.25, Variance: 0.125},
	}
	nan := math.Float32frombits(0x7fc00121)
	inf := float32(math.Inf(1))
	for _, test := range []struct {
		name                string
		change              func(*neuralframework.AdamWStep, []neuralframework.AdamWCell, []float32)
		wrongGradientLength bool
		expected            error
	}{
		{name: "shape", wrongGradientLength: true, expected: neuralframework.ErrAdamWShape},
		{name: "invalid beta", change: func(s *neuralframework.AdamWStep, _ []neuralframework.AdamWCell, _ []float32) {
			s.Beta1 = 1
		}, expected: neuralframework.ErrAdamWScalars},
		{name: "advanced power", change: func(s *neuralframework.AdamWStep, _ []neuralframework.AdamWCell, _ []float32) {
			s.Beta1Power = s.Beta1 + 0.125
		}, expected: neuralframework.ErrAdamWScalars},
		{name: "nonfinite epsilon", change: func(s *neuralframework.AdamWStep, _ []neuralframework.AdamWCell, _ []float32) {
			s.Epsilon = inf
		}, expected: neuralframework.ErrAdamWScalars},
		{name: "decay overflow", change: func(s *neuralframework.AdamWStep, _ []neuralframework.AdamWCell, _ []float32) {
			s.LearningRate, s.WeightDecay = math.MaxFloat32, 2
		}, expected: neuralframework.ErrAdamWScalars},
		{name: "negative decay factor", change: func(s *neuralframework.AdamWStep, _ []neuralframework.AdamWCell, _ []float32) {
			s.LearningRate, s.WeightDecay = 1, 2
		}, expected: neuralframework.ErrAdamWScalars},
		{name: "last negative variance", change: func(_ *neuralframework.AdamWStep, p []neuralframework.AdamWCell, _ []float32) {
			p[1].Variance = -1
		}, expected: neuralframework.ErrAdamWArithmetic},
		{name: "last NaN weight", change: func(_ *neuralframework.AdamWStep, p []neuralframework.AdamWCell, _ []float32) {
			p[1].Weight = nan
		}, expected: neuralframework.ErrAdamWArithmetic},
		{name: "last NaN gradient", change: func(_ *neuralframework.AdamWStep, _ []neuralframework.AdamWCell, g []float32) {
			g[1] = nan
		}, expected: neuralframework.ErrAdamWArithmetic},
		{name: "last gradient square overflow", change: func(_ *neuralframework.AdamWStep, _ []neuralframework.AdamWCell, g []float32) {
			g[1] = math.MaxFloat32
		}, expected: neuralframework.ErrAdamWArithmetic},
		{name: "last unbiased variance overflow", change: func(s *neuralframework.AdamWStep, p []neuralframework.AdamWCell, _ []float32) {
			p[1].Variance = math.MaxFloat32
			s.Beta2, s.Beta2Power = 0.999, 0.999
		}, expected: neuralframework.ErrAdamWArithmetic},
		{name: "last weight overflow", change: func(s *neuralframework.AdamWStep, p []neuralframework.AdamWCell, g []float32) {
			s.LearningRate, s.WeightDecay = math.MaxFloat32, 0
			p[1] = neuralframework.AdamWCell{Weight: math.MaxFloat32}
			g[1] = -1
		}, expected: neuralframework.ErrAdamWArithmetic},
	} {
		t.Run(test.name, func(t *testing.T) {
			step := firstStep()
			page := append([]neuralframework.AdamWCell(nil), baseline...)
			gradient := []float32{1, 0.5}
			if test.change != nil {
				test.change(&step, page, gradient)
			}
			before := append([]neuralframework.AdamWCell(nil), page...)
			if test.wrongGradientLength {
				gradient = gradient[:1]
			}
			err := neuralframework.ApplyAdamWPage(page, gradient, step)
			if !errors.Is(err, test.expected) || !samePage(page, before) {
				t.Fatalf("error or partial write: got %+v, %v; expected %+v, %v", page, err, before, test.expected)
			}
		})
	}
}

func wideOracle(cell neuralframework.AdamWCell, gradient float32, step neuralframework.AdamWStep) neuralframework.AdamWCell {
	// Test values are small enough that widened arithmetic gives the reference
	// sequence of rounded binary32 results without intermediate overflow.
	multiply := func(a, b float32) float32 { return float32(float64(a) * float64(b)) }
	subtract := func(a, b float32) float32 { return float32(float64(a) - float64(b)) }
	add := func(a, b float32) float32 { return float32(float64(a) + float64(b)) }
	divide := func(a, b float32) float32 { return float32(float64(a) / float64(b)) }

	next := neuralframework.AdamWCell{
		Mean: add(multiply(cell.Mean, step.Beta1), multiply(gradient, subtract(1, step.Beta1))),
		Variance: add(multiply(cell.Variance, step.Beta2),
			multiply(multiply(gradient, gradient), subtract(1, step.Beta2))),
	}
	correctedMean := divide(next.Mean, subtract(1, step.Beta1Power))
	correctedVariance := divide(next.Variance, subtract(1, step.Beta2Power))
	deviation := float32(math.Sqrt(float64(correctedVariance)))
	weightDecay := multiply(cell.Weight, subtract(1, multiply(step.LearningRate, step.WeightDecay)))
	weightUpdate := multiply(step.LearningRate, divide(correctedMean, add(deviation, step.Epsilon)))
	next.Weight = subtract(weightDecay, weightUpdate)
	return next
}

func generatedPage(seed uint64, count int) ([]neuralframework.AdamWCell, []float32, neuralframework.AdamWStep) {
	rng := rand.New(rand.NewSource(int64(seed)))
	page := make([]neuralframework.AdamWCell, count)
	gradient := make([]float32, count)
	for i := range page {
		page[i].Weight = float32(rng.Intn(4097)-2048) / 4096
		page[i].Mean = float32(rng.Intn(4097)-2048) / 4096
		page[i].Variance = float32(rng.Intn(2049)) / 4096
		gradient[i] = float32(rng.Intn(4097)-2048) / 4096
	}
	step := firstStep()
	step.LearningRate = float32(rng.Intn(256)) / 256
	step.WeightDecay = float32(rng.Intn(256)) / 256
	step.Epsilon = float32(rng.Intn(64)+1) / 1024
	step.Beta1 = float32(rng.Intn(256)) / 256
	step.Beta2 = float32(rng.Intn(256)) / 256
	step.Beta1Power = float32(step.Beta1 * step.Beta1)
	step.Beta2Power = float32(step.Beta2 * step.Beta2)
	return page, gradient, step
}

func compareAdamWPartitions(t *testing.T, page []neuralframework.AdamWCell, gradient []float32, step neuralframework.AdamWStep, split int) {
	t.Helper()
	want := make([]neuralframework.AdamWCell, len(page))
	chunks := append([]neuralframework.AdamWCell(nil), page...)
	for i, cell := range page {
		want[i] = wideOracle(cell, gradient[i], step)
	}
	if err := neuralframework.ApplyAdamWPage(page, gradient, step); err != nil || !samePage(page, want) {
		t.Fatalf("whole-page result differs from wide reference: %v", err)
	}
	if err := neuralframework.ApplyAdamWPage(chunks[:split], gradient[:split], step); err != nil {
		t.Fatal(err)
	}
	if err := neuralframework.ApplyAdamWPage(chunks[split:], gradient[split:], step); err != nil {
		t.Fatal(err)
	}
	if !samePage(page, chunks) {
		t.Fatal("adjacent pages differ from complete input")
	}
}

func TestAdamWPageGeneratedDifferential(t *testing.T) {
	for seed := uint64(0); seed < 512; seed++ {
		page, gradient, step := generatedPage(seed, int(seed%33))
		compareAdamWPartitions(t, page, gradient, step, int(seed%(uint64(len(page))+1)))
	}
}

func FuzzApplyAdamWPage(f *testing.F) {
	f.Add(uint64(0), uint8(0), uint8(0))
	f.Add(uint64(123), uint8(19), uint8(7))
	f.Add(uint64(0xf46ca37d96), uint8(239), uint8(3))
	f.Fuzz(func(t *testing.T, seed uint64, size, mode uint8) {
		page, gradient, step := generatedPage(seed, int(size)%33)
		if len(page) != 0 && mode&1 == 1 {
			gradient[len(gradient)-1] = math.MaxFloat32
			before := append([]neuralframework.AdamWCell(nil), page...)
			err := neuralframework.ApplyAdamWPage(page, gradient, step)
			if !errors.Is(err, neuralframework.ErrAdamWArithmetic) || !samePage(page, before) {
				t.Fatalf("last-lane overflow changed the page or was accepted: %v", err)
			}
			return
		}
		compareAdamWPartitions(t, page, gradient, step, int(mode)%(len(page)+1))
	})
}
