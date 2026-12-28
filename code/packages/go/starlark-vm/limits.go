// limits.go -- resource bounds for programs that come from repository files.
//
// A BUILD file is code that a pull request author controls.  Starlark has no
// while loop and no recursion, but it can still ask for a billion-element list
// or nest loops until the job times out (CWE-834), or build a value so deeply
// nested that printing it overflows the Go stack, which no recover() can catch
// (CWE-674).  Every one of those has a bound here.
package starlarkvm

// Limits bounds one top-level Interpret call, including everything it loads.
// A zero field means "use the default".
type Limits struct {
	MaxSourceBytes int // one file
	MaxTokens      int // one file
	MaxSteps       int // instructions, loop turns, element visits
	MaxAllocBytes  int // cumulative, approximate
	MaxValueDepth  int // nesting of lists, tuples and dicts
	MaxModules     int // distinct files loaded
	MaxCallDepth   int // nested function calls
}

// DefaultLimits is far above anything the repository's BUILD files need (the
// largest run a few hundred steps).
func DefaultLimits() Limits {
	return Limits{
		MaxSourceBytes: 1 << 20,
		MaxTokens:      100_000,
		MaxSteps:       5_000_000,
		MaxAllocBytes:  64 << 20,
		MaxValueDepth:  100,
		MaxModules:     100,
		MaxCallDepth:   200,
	}
}

// WithDefaults replaces every zero or negative field with its default.
func (l Limits) WithDefaults() Limits {
	d := DefaultLimits()
	pick := func(v *int, def int) {
		if *v <= 0 {
			*v = def
		}
	}
	pick(&l.MaxSourceBytes, d.MaxSourceBytes)
	pick(&l.MaxTokens, d.MaxTokens)
	pick(&l.MaxSteps, d.MaxSteps)
	pick(&l.MaxAllocBytes, d.MaxAllocBytes)
	pick(&l.MaxValueDepth, d.MaxValueDepth)
	pick(&l.MaxModules, d.MaxModules)
	pick(&l.MaxCallDepth, d.MaxCallDepth)
	return l
}

// WithLimits overrides the default resource bounds.
func (th *thread) step(n int) {
	th.steps += n
	if th.steps > th.limits.MaxSteps || n < 0 {
		exceeded("more than %d execution steps", th.limits.MaxSteps)
	}
}

// alloc charges count items of size bytes, BEFORE they are allocated.  The
// division keeps count*size from overflowing for a hostile count.
func (th *thread) alloc(count, size int) {
	if count < 0 || count > (th.limits.MaxAllocBytes-th.allocated)/size {
		exceeded("more than %d bytes allocated", th.limits.MaxAllocBytes)
	}
	th.allocated += count * size
}

// emit records one line of output.  A line is kept until the evaluation ends,
// so it is paid for even when it is empty.
func (th *thread) emit(line string) {
	th.alloc(1, sizeEntry)
	th.alloc(len(line), sizeByte)
	th.output = append(th.output, line)
}

// Approximate sizes charged per item.
const (
	sizeByte  = 1
	sizeElem  = 16
	sizeEntry = 64
)

// deeper guards one level of recursion over a value.
func (th *thread) deeper(depth int) int {
	if depth >= th.limits.MaxValueDepth {
		exceeded("value nested deeper than %d (or containing itself)", th.limits.MaxValueDepth)
	}
	return depth + 1
}
