package starlarkvm

import (
	vm "github.com/adhithyan15/coding-adventures/code/packages/go/virtual-machine"
)

// StarlarkIterator is the state of one running for loop or comprehension. It
// lives on the VM stack; done releases the lock that stops the collection from
// changing while it is walked.
type StarlarkIterator struct {
	Items []interface{}
	Index int
	done  func()
}

// Next returns the next item, or false when there are none left.
func (it *StarlarkIterator) Next() (interface{}, bool) {
	if it.Index >= len(it.Items) {
		return nil, false
	}
	val := it.Items[it.Index]
	it.Index++
	return val, true
}

func (it *StarlarkIterator) release() {
	if it.done != nil {
		it.done()
		it.done = nil
	}
}

// StarlarkResult is what running a program produced. Variables holds plain Go
// values (see Module.Variables).
type StarlarkResult struct {
	Variables map[string]interface{}
	Output    []string
	// Deprecated: Traces is always empty. A snapshot per instruction made
	// memory grow with the number of steps, which the limits cannot allow for
	// a file the host does not trust. The field remains so that code naming
	// it still compiles.
	Traces []vm.VMTrace
}
