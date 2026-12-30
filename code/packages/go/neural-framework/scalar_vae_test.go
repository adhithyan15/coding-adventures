package neuralframework_test

import (
	"encoding/binary"
	"encoding/json"
	"errors"
	"math"
	"math/rand"
	"os"
	"testing"

	nf "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func vaeParameters(v [6]float64) nf.ScalarVAEParameters {
	return nf.ScalarVAEParameters{
		MeanWeight: v[0], MeanBias: v[1],
		LogVarianceWeight: v[2], LogVarianceBias: v[3],
		DecoderWeight: v[4], DecoderBias: v[5],
	}
}

func vaeCoefficients(p nf.ScalarVAEParameters) [6]float64 {
	return [6]float64{
		p.MeanWeight, p.MeanBias, p.LogVarianceWeight,
		p.LogVarianceBias, p.DecoderWeight, p.DecoderBias,
	}
}

func vaeBits(p nf.ScalarVAEParameters) [6]uint64 {
	values := vaeCoefficients(p)
	var words [6]uint64
	for i, value := range values {
		words[i] = math.Float64bits(value)
	}
	return words
}

func mustVAEApprox(t *testing.T, label string, actual, expected, tolerance float64) {
	t.Helper()
	if math.IsNaN(actual) || math.Abs(actual-expected) > tolerance {
		t.Fatalf("%s = %.17g, want %.17g (atol=%g)", label, actual, expected, tolerance)
	}
}

type vaeFixtureParameters struct {
	Encoder struct {
		Mean        struct{ Weight, Bias float64 }
		LogVariance struct{ Weight, Bias float64 } `json:"log_variance"`
	}
	Decoder struct{ Weight, Bias float64 }
}

func (p vaeFixtureParameters) coefficients() nf.ScalarVAEParameters {
	return vaeParameters([6]float64{
		p.Encoder.Mean.Weight, p.Encoder.Mean.Bias, p.Encoder.LogVariance.Weight,
		p.Encoder.LogVariance.Bias, p.Decoder.Weight, p.Decoder.Bias,
	})
}

func TestScalarVAESavedNoiseNN17(t *testing.T) {
	bytes, err := os.ReadFile("../../../specs/fixtures/variational-autoencoder-v1/labs/00-saved-noise-kl-step.json")
	if err != nil {
		t.Fatal(err)
	}
	var fixture struct {
		vaeFixtureParameters
		SchemaVersion int     `json:"schema_version"`
		Tolerance     float64 `json:"absolute_tolerance"`
		Input         float64
		Sample        struct{ Epsilon float64 }
		Objective     struct{ Beta float64 }
		Optimizer     struct {
			LearningRate float64 `json:"learning_rate"`
		}
		Expected struct {
			Forward       map[string]float64
			PostUpdate    map[string]float64 `json:"post_update"`
			GradientCheck struct {
				Epsilon    float64
				Analytical []float64
				Numerical  []float64
			} `json:"gradient_check"`
			UpdatedParameters vaeFixtureParameters `json:"updated_parameters"`
		}
	}
	if err := json.Unmarshal(bytes, &fixture); err != nil {
		t.Fatal(err)
	}
	if fixture.SchemaVersion != 1 || fixture.Tolerance != 1e-9 ||
		len(fixture.Expected.GradientCheck.Analytical) != 6 ||
		len(fixture.Expected.GradientCheck.Numerical) != 6 || fixture.Expected.GradientCheck.Epsilon != 1e-6 {
		t.Fatal("unexpected NN17 fixture format")
	}
	checkTrace := func(trace nf.ScalarVAETrace, expected map[string]float64) {
		t.Helper()
		for name, value := range map[string]float64{
			"mean": trace.Mean, "log_variance": trace.LogVariance,
			"variance": trace.Variance, "standard_deviation": trace.StandardDeviation,
			"noise_contribution": trace.NoiseContribution, "latent": trace.Latent,
			"reconstruction": trace.Reconstruction, "error": trace.Residual,
			"reconstruction_loss": trace.ReconstructionLoss, "kl": trace.KL, "total_loss": trace.Loss,
		} {
			want, ok := expected[name]
			if !ok {
				t.Fatalf("missing fixture field %s", name)
			}
			mustVAEApprox(t, name, value, want, fixture.Tolerance)
		}
	}
	parameters := fixture.coefficients()
	example := nf.ScalarVAEExample{Input: fixture.Input, Epsilon: fixture.Sample.Epsilon}
	beta := fixture.Objective.Beta
	trace, err := parameters.Evaluate(example, beta)
	if err != nil {
		t.Fatal(err)
	}
	checkTrace(trace, fixture.Expected.Forward)
	next, trained, err := parameters.SGD([]nf.ScalarVAEExample{example}, beta, fixture.Optimizer.LearningRate)
	if err != nil {
		t.Fatal(err)
	}
	expectedParameters := vaeCoefficients(fixture.Expected.UpdatedParameters.coefficients())
	for i, value := range vaeCoefficients(next) {
		mustVAEApprox(t, "SGD coefficient", value, expectedParameters[i], fixture.Tolerance)
	}
	for i, value := range vaeCoefficients(trained.Gradient) {
		mustVAEApprox(t, "analytic gradient", value, fixture.Expected.GradientCheck.Analytical[i], fixture.Tolerance)
		up, down := vaeCoefficients(parameters), vaeCoefficients(parameters)
		up[i] += fixture.Expected.GradientCheck.Epsilon
		down[i] -= fixture.Expected.GradientCheck.Epsilon
		one := []nf.ScalarVAEExample{example}
		numeric := (vaeLossOracle(up, one, beta) - vaeLossOracle(down, one, beta)) / (up[i] - down[i])
		mustVAEApprox(t, "fixture central difference", numeric, fixture.Expected.GradientCheck.Numerical[i], fixture.Tolerance)
	}
	after, err := next.Evaluate(example, beta)
	if err != nil {
		t.Fatal(err)
	}
	checkTrace(after, fixture.Expected.PostUpdate)
	if !(after.Loss < trace.Loss) {
		t.Fatalf("saved-sample loss did not fall: %.17g -> %.17g", trace.Loss, after.Loss)
	}
}

// This oracle implements the scalar NN17 objective directly with an
// independent expression and never calls the production forward path.
func vaeLossOracle(v [6]float64, batch []nf.ScalarVAEExample, beta float64) float64 {
	var total float64
	for _, row := range batch {
		mu := v[0]*row.Input + v[1]
		logvar := v[2]*row.Input + v[3]
		z := mu + row.Epsilon*math.Sqrt(math.Exp(logvar))
		r := v[4]*z + v[5] - row.Input
		total += (r*r + beta*(mu*mu+math.Exp(logvar)-1-logvar)) / 2
	}
	return total / float64(len(batch))
}

func TestScalarVAEGeneratedGradients(t *testing.T) {
	random := rand.New(rand.NewSource(217))
	draw := func(scale float64) float64 { return scale * (2*random.Float64() - 1) }
	for caseIndex := 0; caseIndex < 128; caseIndex++ {
		var values [6]float64
		for i := range values {
			values[i] = draw(0.9)
		}
		var rows [8]nf.ScalarVAEExample
		batch := rows[:1+caseIndex%len(rows)]
		for i := range batch {
			batch[i] = nf.ScalarVAEExample{Input: draw(1.6), Epsilon: draw(1.6)}
		}
		beta := []float64{0, 0.1, 0.5, 1}[caseIndex%4]
		got, err := vaeParameters(values).Gradients(batch, beta)
		if err != nil {
			t.Fatal(err)
		}
		mustVAEApprox(t, "generated objective", got.Loss, vaeLossOracle(values, batch, beta), 1e-12)
		for i, analytic := range vaeCoefficients(got.Gradient) {
			up, down := values, values
			up[i] += 1e-6
			down[i] -= 1e-6
			numeric := (vaeLossOracle(up, batch, beta) - vaeLossOracle(down, batch, beta)) / (up[i] - down[i])
			mustVAEApprox(t, "generated central difference", analytic, numeric, 7e-8)
		}
	}
}

func TestScalarVAENoiseAndKLContributeSeparately(t *testing.T) {
	p := vaeParameters([6]float64{0.2, 0.3, -0.35, -0.2, -0.75, 0.1})
	row := nf.ScalarVAEExample{Input: -0.6, Epsilon: 0.85}
	batch := []nf.ScalarVAEExample{row}
	withKL, err := p.Gradients(batch, 0.7)
	if err != nil {
		t.Fatal(err)
	}
	unregularized, err := p.Gradients(batch, 0)
	if err != nil {
		t.Fatal(err)
	}
	if withKL.Gradient.DecoderWeight != unregularized.Gradient.DecoderWeight ||
		withKL.Gradient.DecoderBias != unregularized.Gradient.DecoderBias ||
		withKL.Gradient.MeanBias == unregularized.Gradient.MeanBias ||
		withKL.Gradient.LogVarianceBias == unregularized.Gradient.LogVarianceBias {
		t.Fatal("KL must reach both encoder heads without changing decoder derivatives")
	}
	row.Epsilon = 0
	deterministic, err := p.Gradients([]nf.ScalarVAEExample{row}, 0)
	if err != nil {
		t.Fatal(err)
	}
	if deterministic.Gradient.LogVarianceBias != 0 || unregularized.Gradient.LogVarianceBias == 0 ||
		deterministic.Loss == unregularized.Loss {
		t.Fatal("saved noise must affect reconstruction and the log-variance adjoint")
	}
}

func TestScalarVAEKeepsTinyKLLoss(t *testing.T) {
	for _, logvar := range []float64{-0x1p-40, 0x1p-40, -0.001, 0.001} {
		p := nf.ScalarVAEParameters{LogVarianceBias: logvar}
		got, err := p.Evaluate(nf.ScalarVAEExample{}, 1)
		if err != nil {
			t.Fatal(err)
		}
		// The exact positive tail starts at v²/4. For the stated
		// inputs later terms change the result by less than 0.04%.
		basis := 0.25 * logvar * logvar
		mustVAEApprox(t, "small KL", got.KL, basis, 0.0004*basis)
	}
}

func mustVAEError(t *testing.T, err error, kind nf.ScalarVAEErrorKind, example int) {
	t.Helper()
	var actual *nf.ScalarVAEError
	if !errors.As(err, &actual) || actual.Kind != kind || actual.Example != example {
		t.Fatalf("got error %#v, want kind %s at %d", err, kind, example)
	}
}

func TestScalarVAETypedFailuresAndRetry(t *testing.T) {
	p := vaeParameters([6]float64{0, -1, -0.04, 0, 4, 3.9})
	original := vaeBits(p)
	row := nf.ScalarVAEExample{Input: 0.5}
	valid := []nf.ScalarVAEExample{row}
	bad := []nf.ScalarVAEExample{row, {Input: 0.5, Epsilon: math.Inf(1)}}
	next, trace, err := p.SGD(valid, 0, 1)
	mustVAEError(t, err, nf.ScalarVAEUpdateOutOfRange, -1)
	if vaeBits(next) != original || vaeBits(p) != original || trace != (nf.ScalarVAEBatchResult{}) {
		t.Fatal("late rejected SGD changed parameters or published a partial trace")
	}
	next, trace, err = p.SGD(bad, 0, 0.01)
	mustVAEError(t, err, nf.ScalarVAEInvalidExample, 1)
	if vaeBits(next) != original || trace != (nf.ScalarVAEBatchResult{}) {
		t.Fatal("invalid batch published a partial update")
	}
	next, trace, err = p.SGD(valid, 0, 0.01)
	if err != nil {
		t.Fatal(err)
	}
	if vaeBits(next) == original || vaeBits(p) != original || trace.Loss <= 0 {
		t.Fatal("valid retry did not publish a detached parameter update")
	}

	invalid := p
	invalid.MeanBias = math.NaN()
	_, err = invalid.Evaluate(row, 0)
	mustVAEError(t, err, nf.ScalarVAEInvalidParameters, -1)
	_, err = p.Evaluate(row, math.NaN())
	mustVAEError(t, err, nf.ScalarVAEInvalidBeta, -1)
	_, err = p.Evaluate(nf.ScalarVAEExample{Input: math.Nextafter(2, 3)}, 0)
	mustVAEError(t, err, nf.ScalarVAEInvalidExample, 0)
	_, _, err = p.SGD(valid, 0, 0)
	mustVAEError(t, err, nf.ScalarVAEInvalidRate, -1)
	for _, rows := range [][]nf.ScalarVAEExample{nil, make([]nf.ScalarVAEExample, 257)} {
		_, err = p.Gradients(rows, 0)
		mustVAEError(t, err, nf.ScalarVAEInvalidBatch, -1)
	}
	boundary := make([]nf.ScalarVAEExample, 256)
	for i := range boundary {
		boundary[i] = nf.ScalarVAEExample{Input: 2, Epsilon: -2}
	}
	if _, err := p.Gradients(boundary, 1); err != nil {
		t.Fatalf("inclusive bounds: %v", err)
	}
}

func TestScalarVAETrainingGeneralizesToDisjointSavedSamples(t *testing.T) {
	p := vaeParameters([6]float64{0.23, 0.01, 0.04, -0.15, 0.17, 0.02})
	initial := vaeCoefficients(p)
	var train, holdout []nf.ScalarVAEExample
	for i := 0; i < 20; i++ {
		for _, eps := range []float64{-1.3, -0.6, 0.6, 1.3} {
			train = append(train, nf.ScalarVAEExample{Input: -0.95 + 0.12*float64(i), Epsilon: eps})
		}
	}
	for i := 0; i < 19; i++ {
		for _, eps := range []float64{-1.1, -0.45, 0.45, 1.1} {
			holdout = append(holdout, nf.ScalarVAEExample{Input: -0.89 + 0.12*float64(i), Epsilon: eps})
		}
	}
	baseline, err := p.Gradients(holdout, 0.1)
	if err != nil {
		t.Fatal(err)
	}
	for iteration := 0; iteration < 600; iteration++ {
		p, _, err = p.SGD(train, 0.1, 0.03)
		if err != nil {
			t.Fatalf("step %d: %v", iteration, err)
		}
	}
	fitted, err := p.Gradients(holdout, 0.1)
	if err != nil {
		t.Fatal(err)
	}
	if fitted.Loss >= 0.13 || fitted.ReconstructionLoss >= 0.085 ||
		fitted.Loss >= 0.65*baseline.Loss || fitted.KL <= 0 {
		t.Fatalf("held-out fit insufficient: baseline=%+v fitted=%+v", baseline, fitted)
	}
	mustVAEApprox(t, "held-out objective oracle", fitted.Loss, vaeLossOracle(vaeCoefficients(p), holdout, 0.1), 1e-12)
	for i, value := range vaeCoefficients(p) {
		if value == initial[i] {
			t.Fatalf("coefficient %d was not fitted", i)
		}
	}
	t.Logf("held-out loss %.8f -> %.8f, reconstruction %.8f -> %.8f", baseline.Loss,
		fitted.Loss, baseline.ReconstructionLoss, fitted.ReconstructionLoss)
}

func FuzzScalarVAERollback(f *testing.F) {
	for _, values := range [][10]float64{
		{0.2, 0.3, -0.35, -0.2, -0.75, 0.1, -0.6, 0.85, 0.7, 0.01},
		{0, -1, 0, 0, 4, 3.9, 0.5, 0, 0, 1},
		{math.NaN(), 1, 2, 3, 4, 0, 0, math.Inf(-1), math.NaN(), 0},
	} {
		data := make([]byte, 80)
		for i, value := range values {
			binary.LittleEndian.PutUint64(data[8*i:], math.Float64bits(value))
		}
		f.Add(data)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) != 80 {
			return
		}
		var values [10]float64
		for i := range values {
			values[i] = math.Float64frombits(binary.LittleEndian.Uint64(data[8*i:]))
		}
		p := vaeParameters([6]float64(values[:6]))
		batch := []nf.ScalarVAEExample{{Input: values[6], Epsilon: values[7]}}
		next, trace, err := p.SGD(batch, values[8], values[9])
		if err != nil {
			var typed *nf.ScalarVAEError
			if !errors.As(err, &typed) || vaeBits(next) != vaeBits(p) || trace != (nf.ScalarVAEBatchResult{}) {
				t.Fatal("failed transaction published a partial result")
			}
			return
		}
		for _, value := range vaeCoefficients(next) {
			if math.IsNaN(value) || math.Abs(value) > 4 {
				t.Fatal("successful update was outside the declared parameter domain")
			}
		}
		mustVAEApprox(t, "fuzz objective oracle", trace.Loss, vaeLossOracle([6]float64(values[:6]), batch, values[8]), 2e-12*(1+math.Abs(trace.Loss)))
		repeated, repeatedTrace, err := p.SGD(batch, values[8], values[9])
		if err != nil || vaeBits(next) != vaeBits(repeated) || trace != repeatedTrace {
			t.Fatal("same saved noise and model changed the deterministic transaction")
		}
	})
}
