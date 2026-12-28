// builtins.go -- the functions every program can call.
//
// Each one declares how many arguments it takes and which names it accepts.
// Extra, missing or misspelled arguments are errors, never ignored.
package starlarkvm

import (
	"slices"
	"strconv"
	"strings"
	"unicode/utf16"

	vm "github.com/adhithyan15/coding-adventures/code/packages/go/virtual-machine"
)

// unsupportedBuiltins are names a Starlark or Bazel user might reach for.  Each
// gets a clear error instead of "not defined".
var unsupportedBuiltins = map[string]string{
	"select": "BUILD files choose per platform with _ctx and the cmd_* helpers (spec 15)",
	"struct": "use a dict",
	"bytes":  "bytes values are not implemented",
	"set":    "sets are not implemented; use a dict",
	"dir":    "introspection is not implemented",
	"map":    "not part of Starlark; use a comprehension",
	"filter": "not part of Starlark; use a comprehension",
	"glob":   "not implemented; list source patterns as strings",
}

// signature describes a builtin's parameters: names in positional order, how
// many are required, and whether any number of extra positionals is allowed.
type signature struct {
	params   []string
	required int
	variadic bool
}

// unpack matches a call against the signature.  Result i holds the value for
// params[i]; given[i] says whether it was passed.
func (s signature) unpack(name string, args []Value, kwargs []kwarg) (values []Value, given []bool) {
	values = make([]Value, len(s.params))
	given = make([]bool, len(s.params))
	if len(args) > len(s.params) {
		fail("%s() takes at most %d arguments, got %d", name, len(s.params), len(args))
	}
	for i, a := range args {
		values[i], given[i] = a, true
	}
	for _, kw := range kwargs {
		i := slices.Index(s.params, kw.name)
		if i < 0 {
			fail("%s() got an unexpected keyword argument %s", name, kw.name)
		}
		if given[i] {
			fail("%s() got two values for argument %s", name, kw.name)
		}
		values[i], given[i] = kw.value, true
	}
	for i := range s.required {
		if !given[i] {
			fail("%s() missing required argument %s", name, s.params[i])
		}
	}
	return values, given
}

// plain builds a builtin from a signature and a body.
func plain(name string, sig signature, body func(th *thread, v []Value, given []bool) Value) *Builtin {
	return &Builtin{name: name, fn: func(th *thread, args []Value, kwargs []kwarg) Value {
		v, given := sig.unpack(name, args, kwargs)
		return body(th, v, given)
	}}
}

func sig(required int, params ...string) signature {
	return signature{params: params, required: required}
}

func wantString(fn string, v Value) string {
	s, ok := v.(string)
	if !ok {
		fail("%s needs a string, not %s", fn, typeName(v))
	}
	return s
}

func wantInt(fn string, v Value) int {
	i, ok := v.(int)
	if !ok {
		fail("%s needs an int, not %s", fn, typeName(v))
	}
	return i
}

var universe map[string]*Builtin

// The table is filled in init because some bodies call back into the evaluator,
// which looks names up in this table.
func init() {
	universe = map[string]*Builtin{}
	add := func(name string, s signature, body func(*thread, []Value, []bool) Value) {
		universe[name] = plain(name, s, body)
	}
	raw := func(name string, fn func(*thread, []Value, []kwarg) Value) {
		universe[name] = &Builtin{name: name, fn: fn}
	}

	raw("print", func(th *thread, args []Value, kwargs []kwarg) Value {
		v, given := sig(0, "sep").unpack("print", nil, kwargs)
		sep := " "
		if given[0] {
			sep = wantString("print(sep=)", v[0])
		}
		line := th.joinStr(args, sep)
		th.emit(line)
		// The line also belongs to the running VM's Output. It is copied here,
		// once: every builtin still running would otherwise copy it again.
		if th.current != nil {
			th.current.v.Output = append(th.current.v.Output, line)
		}
		return nil
	})
	raw("fail", func(th *thread, args []Value, kwargs []kwarg) Value {
		v, given := sig(0, "msg", "sep").unpack("fail", nil, kwargs)
		sep := " "
		if given[1] {
			sep = wantString("fail(sep=)", v[1])
		}
		if given[0] {
			args = append([]Value{v[0]}, args...)
		}
		fail("fail: %s", th.joinStr(args, sep))
		return nil
	})
	add("type", sig(1, "x"), func(th *thread, v []Value, _ []bool) Value { return typeName(v[0]) })
	add("bool", sig(0, "x"), func(th *thread, v []Value, _ []bool) Value { return truth(v[0]) })
	add("str", sig(0, "x"), func(th *thread, v []Value, given []bool) Value {
		if !given[0] {
			return ""
		}
		return th.str(v[0])
	})
	add("repr", sig(1, "x"), func(th *thread, v []Value, _ []bool) Value { return th.repr(v[0]) })
	add("int", sig(0, "x", "base"), builtinInt)
	add("float", sig(0, "x"), builtinFloat)
	add("list", sig(0, "x"), func(th *thread, v []Value, given []bool) Value {
		th.alloc(1, sizeEntry)
		if !given[0] {
			return &List{}
		}
		return &List{elems: th.elements(v[0])}
	})
	add("tuple", sig(0, "x"), func(th *thread, v []Value, given []bool) Value {
		if !given[0] {
			return Tuple{}
		}
		return Tuple(th.elements(v[0]))
	})
	raw("dict", func(th *thread, args []Value, kwargs []kwarg) Value {
		d := th.newDict()
		th.updateFrom("dict", d, args, kwargs)
		return d
	})
	add("len", sig(1, "x"), func(th *thread, v []Value, _ []bool) Value {
		switch x := v[0].(type) {
		case string:
			return len(x)
		case Tuple:
			return len(x)
		case *List:
			return len(x.elems)
		case *Dict:
			return len(x.keys)
		}
		fail("%s has no len()", typeName(v[0]))
		return nil
	})
	add("range", sig(1, "start", "stop", "step"), builtinRange)
	add("sorted", sig(1, "x", "key", "reverse"), func(th *thread, v []Value, given []bool) Value {
		items := th.elements(v[0])
		keys := th.keysFor(items, v[1])
		reverse := false
		if given[2] {
			b, ok := v[2].(bool)
			if !ok {
				fail("sorted(reverse=) needs a bool")
			}
			reverse = b
		}
		order := make([]int, len(items))
		for i := range order {
			order[i] = i
		}
		slices.SortStableFunc(order, func(i, j int) int {
			if reverse {
				i, j = j, i
			}
			return th.compare(keys[i], keys[j], 0)
		})
		out := make([]Value, len(items))
		for i, j := range order {
			out[i] = items[j]
		}
		return &List{elems: out}
	})
	add("reversed", sig(1, "x"), func(th *thread, v []Value, _ []bool) Value {
		items := th.elements(v[0])
		slices.Reverse(items)
		return &List{elems: items}
	})
	add("enumerate", sig(1, "x", "start"), func(th *thread, v []Value, given []bool) Value {
		start := 0
		if given[1] {
			start = wantInt("enumerate(start=)", v[1])
		}
		items := th.elements(v[0])
		th.alloc(len(items), 3*sizeElem)
		for i, x := range items {
			items[i] = Tuple{addInt(start, i), x}
		}
		return &List{elems: items}
	})
	raw("zip", func(th *thread, args []Value, kwargs []kwarg) Value {
		signature{}.unpack("zip", nil, kwargs)
		columns := make([][]Value, len(args))
		n := 0
		for i, a := range args {
			columns[i] = th.elements(a)
			if i == 0 || len(columns[i]) < n {
				n = len(columns[i])
			}
		}
		th.alloc(n*(len(args)+1), sizeElem)
		rows := make([]Value, n)
		for i := range rows {
			row := make(Tuple, len(columns))
			for j := range columns {
				row[j] = columns[j][i]
			}
			rows[i] = row
		}
		return &List{elems: rows}
	})
	raw("min", extreme("min", -1))
	raw("max", extreme("max", 1))
	add("abs", sig(1, "x"), func(th *thread, v []Value, _ []bool) Value {
		switch x := v[0].(type) {
		case int:
			if x < 0 {
				return negInt(x)
			}
			return x
		case float64:
			return max(x, -x)
		}
		fail("abs() needs a number, not %s", typeName(v[0]))
		return nil
	})
	add("all", sig(1, "x"), func(th *thread, v []Value, _ []bool) Value {
		return !slices.ContainsFunc(th.elements(v[0]), func(x Value) bool { return !truth(x) })
	})
	add("any", sig(1, "x"), func(th *thread, v []Value, _ []bool) Value {
		return slices.ContainsFunc(th.elements(v[0]), truth)
	})
	add("hasattr", sig(2, "x", "name"), func(th *thread, v []Value, _ []bool) Value {
		name := wantString("hasattr()", v[1])
		th.step(len(name) / 64)
		_, ok := th.method(v[0], name)
		return ok
	})
	add("getattr", sig(2, "x", "name", "default"), func(th *thread, v []Value, given []bool) Value {
		name := wantString("getattr()", v[1])
		th.step(len(name) / 64)
		if m, ok := th.method(v[0], name); ok {
			return m
		}
		if !given[2] {
			fail("%s has no field or method %s", typeName(v[0]), name)
		}
		return v[2]
	})
	// hash() is defined by the specification as Java's String.hashCode:
	// h = 31*h + c over the UTF-16 code units, in 32 bits.
	add("hash", sig(1, "x"), func(th *thread, v []Value, _ []bool) Value {
		s := wantString("hash()", v[0])
		th.step(len(s) / 64)
		th.alloc(len(s), 4)
		var h int32
		for _, unit := range utf16.Encode([]rune(s)) {
			h = 31*h + int32(unit)
		}
		return int(h)
	})
}

// joinStr is str() of each value, joined.
func (th *thread) joinStr(values []Value, sep string) string {
	w := &writer{th: th}
	for i, v := range values {
		if i > 0 {
			w.add(sep)
		}
		w.add(th.str(v))
	}
	return w.out.String()
}

func builtinInt(th *thread, v []Value, given []bool) Value {
	if !given[0] {
		return 0
	}
	base := 10
	if given[1] {
		base = wantInt("int(base=)", v[1])
		if _, ok := v[0].(string); !ok {
			fail("int() takes a base only with a string")
		}
		if base != 0 && (base < 2 || base > 36) {
			fail("int() base must be 0 or between 2 and 36")
		}
	}
	switch x := v[0].(type) {
	case int:
		return x
	case bool:
		if x {
			return 1
		}
		return 0
	case float64:
		return floatToInt(x)
	case string:
		th.step(len(x) / 64)
		text, sign := x, ""
		if text != "" && (text[0] == '+' || text[0] == '-') {
			sign, text = text[:1], text[1:]
		}
		// A 0x, 0o or 0b prefix is accepted when it agrees with the base.
		for prefix, b := range map[string]int{"0x": 16, "0o": 8, "0b": 2} {
			if len(text) > 2 && strings.EqualFold(text[:2], prefix) && (base == 0 || base == b) {
				text, base = text[2:], b
				break
			}
		}
		if base == 0 {
			if len(text) > 1 && text[0] == '0' && strings.Trim(text, "0") != "" {
				fail("invalid int literal %q", x)
			}
			base = 10
		}
		n, err := strconv.ParseInt(sign+text, base, strconv.IntSize)
		if err != nil || strings.HasPrefix(text, "+") || strings.HasPrefix(text, "-") {
			fail("invalid or out of range int literal %q", x)
		}
		return int(n)
	}
	fail("int() cannot convert %s", typeName(v[0]))
	return nil
}

func builtinFloat(th *thread, v []Value, given []bool) Value {
	if !given[0] {
		return 0.0
	}
	switch x := v[0].(type) {
	case int, float64:
		return toFloat(x)
	case bool:
		if x {
			return 1.0
		}
		return 0.0
	case string:
		th.step(len(x) / 64)
		f, err := strconv.ParseFloat(x, 64)
		if err != nil || strings.ContainsAny(x, "_xX") {
			fail("invalid float literal %q", x)
		}
		return f
	}
	fail("float() cannot convert %s", typeName(v[0]))
	return nil
}

func builtinRange(th *thread, v []Value, given []bool) Value {
	start, stop, step := 0, wantInt("range()", v[0]), 1
	if given[1] {
		start, stop = stop, wantInt("range()", v[1])
	}
	if given[2] {
		step = wantInt("range()", v[2])
	}
	if step == 0 {
		fail("range() step must not be zero")
	}
	// The length is computed in unsigned arithmetic so that extreme bounds
	// cannot overflow, and charged before anything is allocated.
	var count uint
	if step > 0 && stop > start {
		count = (uint(stop)-uint(start)-1)/uint(step) + 1
	} else if step < 0 && start > stop {
		count = (uint(start)-uint(stop)-1)/(-uint(step)) + 1
	}
	if count > uint(th.limits.MaxAllocBytes) {
		exceeded("range() is too large")
	}
	th.alloc(int(count), sizeElem)
	th.step(int(count))
	out := make([]Value, count)
	for i := range out {
		out[i] = start + i*step
	}
	return &List{elems: out}
}

// keysFor applies an optional key function.
func (th *thread) keysFor(items []Value, key Value) []Value {
	if key == nil {
		return items
	}
	th.alloc(len(items), sizeElem)
	keys := make([]Value, len(items))
	for i, x := range items {
		keys[i] = th.current.call(key, []Value{x}, nil)
	}
	return keys
}

// extreme is min (want -1) and max (want 1).
func extreme(name string, want int) func(*thread, []Value, []kwarg) Value {
	return func(th *thread, args []Value, kwargs []kwarg) Value {
		v, _ := sig(0, "key").unpack(name, nil, kwargs)
		if len(args) == 1 {
			args = th.elements(args[0])
		}
		if len(args) == 0 {
			fail("%s() of an empty sequence", name)
		}
		keys := th.keysFor(args, v[0])
		best := 0
		for i := 1; i < len(args); i++ {
			if th.compare(keys[i], keys[best], 0) == want {
				best = i
			}
		}
		return args[best]
	}
}

// RegisterAllBuiltins registers the builtins with a GenericVM's own table, for
// tools that inspect it. Starlark programs reach them by name through
// LOAD_NAME, with or without this call. Arguments here are positional only.
func RegisterAllBuiltins(v *vm.GenericVM) {
	th := NewThread(Config{}).state
	th.current = &machine{thread: th, v: v, frame: &frame{}}
	for name, b := range universe {
		v.RegisterBuiltin(name, func(args ...interface{}) interface{} {
			return b.fn(th, args, nil)
		})
	}
}
