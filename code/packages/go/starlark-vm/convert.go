// convert.go -- the boundary between Starlark values and plain Go values.
//
// Callers (the build tool) see []interface{} and map[string]interface{}; the
// evaluator needs values with identity and a frozen flag.
package starlarkvm

import "sort"

// importValue converts a Go value supplied through WithGlobals.  The result is
// frozen: a BUILD file may read _ctx but not rewrite it for the next file.
func (th *thread) importValue(v interface{}, depth int) Value {
	th.step(1)
	switch v := v.(type) {
	case nil, bool, int, float64, string, *StarlarkFunction, *Builtin:
		return v
	case Tuple:
		return Tuple(th.importAll(v, th.deeper(depth)))
	case []interface{}:
		return &List{elems: th.importAll(v, th.deeper(depth)), frozen: true}
	case []string:
		out := make([]Value, len(v))
		for i, s := range v {
			out[i] = s
		}
		return &List{elems: out, frozen: true}
	case map[string]interface{}:
		depth = th.deeper(depth)
		keys := make([]string, 0, len(v))
		for k := range v {
			keys = append(keys, k)
		}
		sort.Strings(keys) // a Go map has no order; choose one
		d := newDict()
		for _, k := range keys {
			th.dictSet(d, k, th.importValue(v[k], depth))
		}
		d.frozen = true
		return d
	}
	fail("unsupported global of Go type %T", v)
	return nil
}

func (th *thread) importAll(in []interface{}, depth int) []Value {
	th.alloc(len(in), sizeElem)
	out := make([]Value, len(in))
	for i, x := range in {
		out[i] = th.importValue(x, depth)
	}
	return out
}

// exportValue converts a result for the caller.
//
// A dict whose keys are all strings becomes map[string]interface{}.  If any
// key is not a string, EVERY key is written in repr form, so the string "1" and
// the int 1 stay distinct.
func (th *thread) exportValue(v Value, depth int) interface{} {
	th.step(1)
	switch v := v.(type) {
	case Tuple:
		return th.exportAll(v, th.deeper(depth))
	case *List:
		return th.exportAll(v.elems, th.deeper(depth))
	case *Dict:
		depth = th.deeper(depth)
		allStrings := true
		for _, k := range v.keys {
			if _, ok := k.(string); !ok {
				allStrings = false
			}
		}
		th.alloc(len(v.keys), sizeEntry)
		out := make(map[string]interface{}, len(v.keys))
		for i, k := range v.keys {
			name, _ := k.(string)
			if !allStrings {
				name = th.repr(k)
			}
			out[name] = th.exportValue(v.values[i], depth)
		}
		return out
	}
	return v
}

func (th *thread) exportAll(in []Value, depth int) []interface{} {
	th.alloc(len(in), sizeElem)
	out := make([]interface{}, len(in))
	for i, x := range in {
		out[i] = th.exportValue(x, depth)
	}
	return out
}
