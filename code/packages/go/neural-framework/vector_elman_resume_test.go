package neuralframework_test

import (
	"bytes"
	"context"
	"crypto/sha256"
	"fmt"
	"math"
	"math/rand"
	"os"
	"os/exec"
	"strconv"
	"testing"
	"time"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

const elmanWorkerEnv = "CODING_ADVENTURES_TEST_ELMAN_RESUME_STEP"

type elmanTrainingExample struct {
	inputs  []float64
	initial []float64
	target  []float64
}

func vectorElmanCorpus(seed int64, count int) []elmanTrainingExample {
	teacher := nn.VectorElmanParameters{
		InputWeights: []float64{.75, -.52}, RecurrentWeights: nn.Grid{{.36, -.22}, {.17, .39}},
		Biases: []float64{.09, -.13},
	}
	rng := rand.New(rand.NewSource(seed))
	next := func() float64 { return rng.Float64()*2 - 1 }
	corpus := make([]elmanTrainingExample, count)
	for i := range corpus {
		input := []float64{next(), next(), next(), next()}
		initial := []float64{next() / 2, next() / 2}
		target, _ := elmanReference(teacher, input, initial, nil)
		corpus[i] = elmanTrainingExample{inputs: input, initial: initial, target: target}
	}
	return corpus
}

func elmanTrainTo(t testing.TB, model *nn.VectorElman, examples []elmanTrainingExample, step uint64) *nn.VectorElman {
	t.Helper()
	for model.Step() < step {
		example := examples[model.Step()%uint64(len(examples))]
		next, _, err := model.TrainStep(example.inputs, example.initial, example.target, 0.08)
		if err != nil {
			t.Fatal(err)
		}
		model = next
	}
	return model
}

func TestVectorElmanTrainInFreshProcesses(t *testing.T) {
	const split, end uint64 = 371, 2048
	const trainingSeed, holdoutSeed = 20853, 31881
	train := vectorElmanCorpus(trainingSeed, 64)
	if stop := os.Getenv(elmanWorkerEnv); stop != "" {
		step, err := strconv.ParseUint(stop, 10, 64)
		if err != nil || (step != split && step != end) {
			t.Fatalf("invalid child terminal step %q", stop)
		}
		model, err := nn.ReadVectorElmanCheckpoint(os.Stdin)
		if err != nil {
			t.Fatal(err)
		}
		record := elmanMarshal(t, elmanTrainTo(t, model, train, step))
		if n, err := os.Stdout.Write(record); n != len(record) || err != nil {
			t.Fatalf("child checkpoint transfer: %d, %v", n, err)
		}
		os.Exit(0)
	}

	before, err := nn.NewVectorElman(4, nn.VectorElmanParameters{
		InputWeights: []float64{.43, -.27}, RecurrentWeights: nn.Grid{{.10, -.06}, {-.08, .19}},
		Biases: []float64{.03, -.025},
	})
	if err != nil {
		t.Fatal(err)
	}
	full := elmanTrainTo(t, before, train, end)
	binary, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	run := func(input []byte, end uint64) []byte {
		t.Helper()
		ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
		defer cancel()
		command := exec.CommandContext(ctx, binary, "-test.run=^TestVectorElmanTrainInFreshProcesses$")
		command.Env = append(os.Environ(), elmanWorkerEnv+"="+fmt.Sprint(end))
		command.Stdin = bytes.NewReader(input)
		output, err := command.CombinedOutput()
		if err != nil {
			t.Fatalf("fresh process ending at step %d: %v: %s", end, err, output)
		}
		return output
	}
	mid := run(elmanMarshal(t, before), split)
	midModel, err := nn.ParseVectorElmanCheckpoint(mid)
	if err != nil || midModel.Step() != split {
		t.Fatalf("intermediate checkpoint did not carry step %d: %v", split, err)
	}
	final := run(mid, end)
	if !bytes.Equal(final, elmanMarshal(t, full)) {
		t.Fatalf("fresh continuation did not match uninterrupted bytes")
	}
	after, err := nn.ParseVectorElmanCheckpoint(final)
	if err != nil || after.Step() != end {
		t.Fatalf("restored terminal counter=%v, err=%v", after, err)
	}
	evaluate := func(model *nn.VectorElman) float64 {
		t.Helper()
		holdout := vectorElmanCorpus(holdoutSeed, 32)
		var total float64
		for _, example := range holdout {
			prediction, err := model.Predict(example.inputs, example.initial)
			if err != nil {
				t.Fatal(err)
			}
			for j, value := range prediction {
				diff := value - example.target[j]
				total += diff * diff
			}
		}
		return total / float64(2*len(holdout))
	}
	baseLoss, trainedLoss := evaluate(before), evaluate(after)
	if !(trainedLoss < baseLoss/50) {
		t.Fatalf("held-out MSE %.8g to %.8g", baseLoss, trainedLoss)
	}
	old, fitted := elmanParameterRows(before.Parameters()), elmanParameterRows(after.Parameters())
	var moved int
	for i, row := range old {
		for j, value := range row {
			if math.Abs(value-fitted[i][j]) < .001 {
				t.Fatalf("parameter [%d,%d] did not meaningfully train", i, j)
			}
			moved++
		}
	}
	left, right := []float64{1, 0, -1, 0}, []float64{-1, 0, 1, 0}
	initial := []float64{0, 0}
	leftState, err := after.Predict(left, initial)
	if err != nil {
		t.Fatal(err)
	}
	rightState, err := after.Predict(right, initial)
	if err != nil || math.Abs(leftState[0]-rightState[0]) < .15 {
		t.Fatalf("fit missed order difference for equal last inputs and bags: %v, %v, %v", leftState, rightState, err)
	}
	t.Logf("native updates %d; split %d plus %d; %d parameters trained; 32-row held-out MSE %.9g → %.9g; split sha256 %x; final sha256 %x",
		end, split, end-split, moved, baseLoss, trainedLoss, sha256.Sum256(mid), sha256.Sum256(final))
}
