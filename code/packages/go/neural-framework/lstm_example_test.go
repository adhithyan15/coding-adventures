package neuralframework_test

import (
	"fmt"

	models "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func ExampleLSTM() {
	half := models.LSTMGate{
		Input: []float64{0}, Recurrent: []float64{0}, Bias: []float64{0},
	}
	candidate := models.LSTMGate{
		Input: []float64{1}, Recurrent: []float64{.25}, Bias: []float64{0},
	}
	model, err := models.NewLSTM(2, models.LSTMParameters{
		Input: half, Forget: half, Candidate: candidate, Read: half,
	})
	if err != nil {
		panic(err)
	}
	samples, target := []float64{.5, 0}, []float64{.25}
	trace, err := model.Predict(samples)
	if err != nil {
		panic(err)
	}
	next, before, err := model.SGD(samples, target, .05)
	if err != nil {
		panic(err)
	}
	after, err := next.Gradients(samples, target)
	if err != nil {
		panic(err)
	}
	fmt.Println(len(trace.Cells), len(trace.Hidden), after.Loss < before.Loss)
	// Output:
	// 2 2 true
}
