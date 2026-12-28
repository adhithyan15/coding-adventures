// values.go -- the runtime values.
//
//	Starlark   Go inside the evaluator
//	None       nil
//	bool       bool
//	int        int (64-bit; overflow is an error)
//	float      float64
//	string     string
//	tuple      Tuple
//	list       *List   (a pointer: append must be seen by every holder)
//	dict       *Dict   (insertion ordered)
//	function   *Function, *Builtin
//
// Lists and dicts carry two flags.  "frozen" is set once a module has finished
// running, so that what one BUILD file loads cannot be changed by another.
// "iterating" counts active loops, because changing a collection while walking
// it is an error in Starlark.
package starlarkvm

import (
	"math"
	"strconv"
	"strings"

	vm "github.com/adhithyan15/coding-adventures/code/packages/go/virtual-machine"
)

// Value is any Starlark value.
type Value = interface{}

// Tuple is an immutable sequence.
type Tuple []Value

// List is a mutable sequence.
type List struct {
	elems     []Value
	frozen    bool
	iterating int
}

// Dict is a mutable mapping that remembers insertion order.
type Dict struct {
	keys, values []Value
	index        map[string]int // encoded key -> position
	frozen       bool
	iterating    int
}

func newDict() *Dict { return &Dict{index: map[string]int{}} }

// newDict is a dict a program asked for: even an empty one is charged.
func (th *thread) newDict() *Dict {
	th.alloc(1, sizeEntry)
	return newDict()
}

// StarlarkFunction is a def or lambda: its bytecode, the frame it closed over
// and the globals of the module that defines it (so that a loaded function
// reads its own module's names, not its caller's).
type StarlarkFunction struct {
	Name     string
	Code     vm.CodeObject
	params   []string
	stars    []string // per parameter: "", "*" or "**"
	hasDef   []bool
	locals   []string // slot names; the parameters are the first slots
	defaults []Value  // one per parameter; meaningful where hasDef
	parent   *frame
	globals  map[string]Value
}

// Builtin is a function implemented in Go, possibly bound to a receiver.
type Builtin struct {
	name string
	fn   func(th *thread, args []Value, kwargs []kwarg) Value
	recv Value // the value a method is bound to, so that freeze() reaches it
}

// Name is the builtin's name.
func (b *Builtin) Name() string { return b.name }

// typeName is what type() reports.
func typeName(v Value) string {
	switch v.(type) {
	case nil:
		return "NoneType"
	case bool:
		return "bool"
	case int:
		return "int"
	case float64:
		return "float"
	case string:
		return "string"
	case Tuple:
		return "tuple"
	case *List:
		return "list"
	case *Dict:
		return "dict"
	case *StarlarkFunction:
		return "function"
	case *Builtin:
		return "builtin_function_or_method"
	}
	fail("internal value of type %T", v)
	return ""
}

func truth(v Value) bool {
	switch v := v.(type) {
	case nil:
		return false
	case bool:
		return v
	case int:
		return v != 0
	case float64:
		return v != 0
	case string:
		return v != ""
	case Tuple:
		return len(v) > 0
	case *List:
		return len(v.elems) > 0
	case *Dict:
		return len(v.keys) > 0
	}
	return true
}

// ── Keys ───────────────────────────────────────────────────────────────

// hashKey encodes a hashable value so that equal values encode equally
// (1 and 1.0) and different types never collide ("1" and 1).  Strings are
// length-prefixed so a tuple's encoding cannot be forged.
func (th *thread) hashKey(v Value, depth int) string {
	th.step(1)
	switch v := v.(type) {
	case nil:
		return "n"
	case bool:
		return "b" + strconv.FormatBool(v)
	case int:
		return "i" + strconv.Itoa(v)
	case float64:
		if v == math.Trunc(v) && v >= math.MinInt64 && v < math.MaxInt64 {
			return "i" + strconv.FormatInt(int64(v), 10)
		}
		return "f" + strconv.FormatFloat(v, 'g', -1, 64)
	case string:
		th.alloc(len(v), sizeByte)
		return "s" + strconv.Itoa(len(v)) + ":" + v
	case Tuple:
		depth = th.deeper(depth)
		var out strings.Builder
		out.WriteString("t" + strconv.Itoa(len(v)) + "(")
		for _, x := range v {
			k := th.hashKey(x, depth)
			th.alloc(len(k), sizeByte)
			out.WriteString(k)
		}
		return out.String()
	}
	fail("unhashable type: %s", typeName(v))
	return ""
}

func (th *thread) dictGet(d *Dict, key Value) (Value, bool) {
	i, ok := d.index[th.hashKey(key, 0)]
	if !ok {
		return nil, false
	}
	return d.values[i], true
}

func mutable(frozen bool, iterating int, what string) {
	switch {
	case frozen:
		fail("cannot modify a frozen %s", what)
	case iterating > 0:
		fail("cannot modify a %s while iterating over it", what)
	}
}

func (d *Dict) mutate() { mutable(d.frozen, d.iterating, "dict") }
func (l *List) mutate() { mutable(l.frozen, l.iterating, "list") }

func (th *thread) dictSet(d *Dict, key, value Value) {
	d.mutate()
	k := th.hashKey(key, 0)
	if i, ok := d.index[k]; ok {
		d.values[i] = value
		return
	}
	th.alloc(1, sizeEntry)
	d.index[k] = len(d.keys)
	d.keys = append(d.keys, key)
	d.values = append(d.values, value)
}

// dictDelete removes a key, reporting its value.
func (th *thread) dictDelete(d *Dict, key Value) (Value, bool) {
	d.mutate()
	k := th.hashKey(key, 0)
	i, ok := d.index[k]
	if !ok {
		return nil, false
	}
	value := d.values[i]
	delete(d.index, k)
	d.keys = append(d.keys[:i], d.keys[i+1:]...)
	d.values = append(d.values[:i], d.values[i+1:]...)
	th.step(len(d.keys)) // the whole index is renumbered
	for other, j := range d.index {
		if j > i {
			d.index[other] = j - 1
		}
	}
	return value, true
}

func (th *thread) newList(elems []Value) *List {
	th.alloc(len(elems), sizeElem)
	return &List{elems: elems}
}

// iterate returns a snapshot of v's elements and a function the caller runs
// when done; until then v cannot be modified.  Strings are not iterable.
func (th *thread) iterate(v Value) ([]Value, func()) {
	switch v := v.(type) {
	case Tuple:
		return v, func() {}
	case *List:
		v.iterating++
		return v.elems, func() { v.iterating-- }
	case *Dict:
		v.iterating++
		return v.keys, func() { v.iterating-- }
	}
	fail("%s is not iterable", typeName(v))
	return nil, nil
}

// elements is a private copy of an iterable's items.
func (th *thread) elements(v Value) []Value {
	items, done := th.iterate(v)
	done()
	th.alloc(len(items), sizeElem)
	th.step(len(items))
	return append([]Value(nil), items...)
}

// ── Freezing ───────────────────────────────────────────────────────────

// freeze makes every value reachable from the roots immutable.  It uses a
// work list rather than recursion, so no structure is too deep for it, and it
// remembers what it has seen, so cycles end and a value shared many times over
// is walked once.
func freeze(roots []Value) {
	seen := map[interface{}]bool{}
	for len(roots) > 0 {
		v := roots[len(roots)-1]
		roots = roots[:len(roots)-1]
		switch v := v.(type) {
		case Tuple:
			// A tuple is identified by where its elements live: without this,
			// t = (t, t) repeated 40 times would be walked 2^40 times.
			if len(v) > 0 && !seen[&v[0]] {
				seen[&v[0]] = true
				roots = append(roots, v...)
			}
		case *Builtin:
			if v.recv != nil && !seen[v] {
				seen[v] = true
				roots = append(roots, v.recv)
			}
		case *List:
			if !v.frozen {
				v.frozen = true
				roots = append(roots, v.elems...)
			}
		case *Dict:
			if !v.frozen {
				v.frozen = true
				roots = append(roots, v.keys...)
				roots = append(roots, v.values...)
			}
		case *StarlarkFunction:
			if seen[v] {
				continue
			}
			seen[v] = true
			roots = append(roots, v.defaults...)
			for f := v.parent; f != nil && !seen[f]; f = f.parent {
				seen[f] = true
				roots = append(roots, f.slots...)
			}
		}
	}
}
