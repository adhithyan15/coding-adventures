# NN41b: Binary32 AdamW page updates for Go

An application can apply one AdamW update to each page of a model. The
application advances the beta powers once per global optimizer step, passes
the same scalars to every page, and owns the cursor and publication boundary.

## Go interface

```go
type AdamWCell struct {
    Weight   float32
    Mean     float32
    Variance float32
}

type AdamWStep struct {
    LearningRate float32
    WeightDecay  float32
    Epsilon      float32
    Beta1        float32
    Beta2        float32
    Beta1Power   float32
    Beta2Power   float32
}

func ApplyAdamWPage(page []AdamWCell, gradient []float32, step AdamWStep) error
```

Each cell holds a weight and its uncorrected first and second moments. The
gradient position corresponds to the same cell position. The two slices
have different element types and ordinary Go cannot create overlapping
storage for them. The caller gives the function exclusive access to the page
and keeps the gradient stable throughout the call.

`Beta1Power` and `Beta2Power` are the already-advanced binary32 powers for this
update. For example, when both persisted powers start at one, the first global
step multiplies each by its beta before calling the writer. The writer uses
the supplied powers without advancing them.

## Admission and publication

A length mismatch returns `ErrAdamWShape`. Equal empty slices admit any valid
step and perform no update.

The step scalars must be finite. The learning rate and weight decay are
nonnegative, epsilon is positive, the betas are in `[0, 1)`, and each power
is in `[0, beta]` for its corresponding beta. The product of rate and weight
decay must round to a finite number at most one. Invalid step values return
`ErrAdamWScalars`.

Every weight, moment, and gradient input must be finite and every variance
must be nonnegative. The arithmetic steps below must produce finite
intermediates. An invalid input word or arithmetic result returns
`ErrAdamWArithmetic`. A refusal leaves all page cell bits untouched. The
gradient slice is read-only.

The writer validates the entire page before writing. It can then recompute the
same arithmetic and replace each cell in place, without a scratch page or host
capability. Any larger transaction across pages belongs to the caller's
checkpoint and publication policy.

## Arithmetic

`f32` means a separate round to binary32 at each indicated operation. These
roundings apply across a multiply followed by an add or subtract. The square
root uses binary64 and rounds its result once to binary32.

```text
a1 = f32(1 - Beta1)
a2 = f32(1 - Beta2)
c1 = f32(1 - Beta1Power)
c2 = f32(1 - Beta2Power)
decay = f32(1 - f32(LearningRate * WeightDecay))

mean = f32(f32(old.Mean * Beta1) + f32(gradient * a1))
square = f32(gradient * gradient)
variance = f32(f32(old.Variance * Beta2) + f32(square * a2))
mean_hat = f32(mean / c1)
variance_hat = f32(variance / c2)
deviation = f32(sqrt(f64(variance_hat)))
denominator = f32(deviation + Epsilon)
adjustment = f32(mean_hat / denominator)
weight = f32(f32(old.Weight * decay) - f32(adjustment * LearningRate))
```

The accepted cell is `{weight, mean, variance}`. Given the same stable inputs
and step, updating adjacent page slices produces the same cells as updating
their concatenation in one call.
