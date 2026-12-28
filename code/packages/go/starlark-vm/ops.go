// ops.go -- operators.  Each pair of operand types is listed; anything else is
// a type error.  Integer arithmetic is checked: a wrapped-around result would
// be exactly the kind of silent wrong value this package exists to prevent.
package starlarkvm

import (
	"math"
	"strings"
)

func isNumber(v Value) bool {
	switch v.(type) {
	case int, float64:
		return true
	}
	return false
}

func toFloat(v Value) float64 {
	switch v := v.(type) {
	case int:
		return float64(v)
	case float64:
		return v
	}
	fail("expected a number, not %s", typeName(v))
	return 0
}

func floatToInt(f float64) int {
	if math.IsNaN(f) || f < math.MinInt64 || f >= math.MaxInt64 {
		fail("%s does not fit in an integer", formatFloat(f))
	}
	return int(f)
}

func overflow(op string) { fail("integer overflow in %s (int is 64-bit)", op) }

func addInt(a, b int) int {
	c := a + b
	if (c > a) != (b > 0) {
		overflow("+")
	}
	return c
}

func subInt(a, b int) int {
	c := a - b
	if (c < a) != (b > 0) {
		overflow("-")
	}
	return c
}

func mulInt(a, b int) int {
	if a == 0 || b == 0 {
		return 0
	}
	c := a * b
	if c/b != a || a == -1 && b == math.MinInt || b == -1 && a == math.MinInt {
		overflow("*")
	}
	return c
}

func negInt(a int) int {
	if a == math.MinInt {
		overflow("-")
	}
	return -a
}

// floorDiv and floorMod round toward negative infinity, as Python does:
//
//	 7 // 2 =  3     7 % -2 = -1
//	-7 // 2 = -4    -7 %  2 =  1
func floorDiv(a, b int) int {
	if b == -1 {
		return negInt(a)
	}
	q := a / b
	if a%b != 0 && (a < 0) != (b < 0) {
		q--
	}
	return q
}

func floorMod(a, b int) int {
	r := a % b
	if r != 0 && (r < 0) != (b < 0) {
		r += b
	}
	return r
}

func (th *thread) power(a, b int) int {
	if b < 0 {
		fail("negative integer exponent; use a float base")
	}
	result := 1
	for ; b > 0; b >>= 1 {
		th.step(1)
		if b&1 == 1 {
			result = mulInt(result, a)
		}
		if b > 1 {
			a = mulInt(a, a)
		}
	}
	return result
}

// repeat is sequence * n.
func (th *thread) repeat(elems []Value, n int) []Value {
	n = max(n, 0)
	if len(elems) == 0 {
		return []Value{}
	}
	if n > th.limits.MaxAllocBytes/len(elems) {
		exceeded("repetition is too large")
	}
	th.alloc(n*len(elems), sizeElem)
	out := make([]Value, 0, n*len(elems))
	for range n {
		out = append(out, elems...)
	}
	return out
}

func (th *thread) concat(a, b []Value) []Value {
	th.alloc(len(a)+len(b), sizeElem)
	th.step(len(a) + len(b))
	return append(append(make([]Value, 0, len(a)+len(b)), a...), b...)
}

func (th *thread) unary(op string, x Value) Value {
	switch v := x.(type) {
	case int:
		switch op {
		case "-":
			return negInt(v)
		case "+":
			return v
		case "~":
			return ^v
		}
	case float64:
		switch op {
		case "-":
			return -v
		case "+":
			return v
		}
	}
	if op == "not" {
		return !truth(x)
	}
	fail("unsupported operand for unary %s: %s", op, typeName(x))
	return nil
}

// binary applies every operator except "and" and "or", which short-circuit.
func (th *thread) binary(op string, x, y Value) Value {
	th.step(1)
	switch op {
	case "==":
		return th.equal(x, y, 0)
	case "!=":
		return !th.equal(x, y, 0)
	case "<":
		return th.compare(x, y, 0) < 0
	case "<=":
		return th.compare(x, y, 0) <= 0
	case ">":
		return th.compare(x, y, 0) > 0
	case ">=":
		return th.compare(x, y, 0) >= 0
	case "in":
		return th.contains(y, x)
	case "not in":
		return !th.contains(y, x)
	}
	switch a := x.(type) {
	case int:
		switch b := y.(type) {
		case int:
			return th.intOp(op, a, b)
		case float64:
			return floatOp(op, float64(a), b)
		case string:
			if op == "*" {
				return th.repeatString(b, a)
			}
		case *List:
			if op == "*" {
				return &List{elems: th.repeat(b.elems, a)}
			}
		case Tuple:
			if op == "*" {
				return Tuple(th.repeat(b, a))
			}
		}
	case float64:
		if isNumber(y) {
			return floatOp(op, a, toFloat(y))
		}
	case string:
		switch b := y.(type) {
		case string:
			if op == "+" {
				th.alloc(len(a)+len(b), sizeByte)
				return a + b
			}
		case int:
			if op == "*" {
				return th.repeatString(a, b)
			}
		}
		if op == "%" {
			return th.percent(a, y)
		}
	case *List:
		switch b := y.(type) {
		case *List:
			if op == "+" {
				return &List{elems: th.concat(a.elems, b.elems)}
			}
		case int:
			if op == "*" {
				return &List{elems: th.repeat(a.elems, b)}
			}
		}
	case Tuple:
		switch b := y.(type) {
		case Tuple:
			if op == "+" {
				return Tuple(th.concat(a, b))
			}
		case int:
			if op == "*" {
				return Tuple(th.repeat(a, b))
			}
		}
	case *Dict:
		if b, ok := y.(*Dict); ok && op == "|" {
			d := th.newDict()
			th.dictUpdate(d, a)
			th.dictUpdate(d, b)
			return d
		}
	}
	fail("unsupported operand types for %s: %s and %s", op, typeName(x), typeName(y))
	return nil
}

func (th *thread) dictUpdate(into, from *Dict) {
	for i, k := range from.keys {
		th.dictSet(into, k, from.values[i])
	}
}

func (th *thread) repeatString(s string, n int) string {
	n = max(n, 0)
	if s == "" {
		return ""
	}
	th.alloc(n, len(s))
	return strings.Repeat(s, n)
}

func (th *thread) intOp(op string, a, b int) Value {
	switch op {
	case "+":
		return addInt(a, b)
	case "-":
		return subInt(a, b)
	case "*":
		return mulInt(a, b)
	case "&":
		return a & b
	case "|":
		return a | b
	case "^":
		return a ^ b
	case "**":
		return th.power(a, b)
	case "<<":
		if b < 0 || a != 0 && (b >= 64 || a<<b>>b != a) {
			overflow("<<")
		}
		return a << min(b, 63)
	case ">>":
		if b < 0 {
			fail("negative shift count")
		}
		return a >> min(b, 63)
	case "/":
		return floatOp(op, float64(a), float64(b))
	case "//", "%":
		if b == 0 {
			fail("division by zero")
		}
		if op == "//" {
			return floorDiv(a, b)
		}
		return floorMod(a, b)
	}
	fail("unsupported operator %s for int", op)
	return nil
}

func floatOp(op string, a, b float64) Value {
	switch op {
	case "+":
		return a + b
	case "-":
		return a - b
	case "*":
		return a * b
	case "**":
		return math.Pow(a, b)
	case "/", "//", "%":
		if b == 0 {
			fail("division by zero")
		}
		switch op {
		case "/":
			return a / b
		case "//":
			return math.Floor(a / b)
		}
		r := math.Mod(a, b)
		if r != 0 && (r < 0) != (b < 0) {
			r += b
		}
		return r
	}
	fail("unsupported operator %s for float", op)
	return nil
}

// equal is structural equality.  Values of different types are unequal, except
// that 1 == 1.0.  A bool is never equal to a number.
func (th *thread) equal(x, y Value, depth int) bool {
	th.step(1)
	switch a := x.(type) {
	case nil, bool:
		return x == y
	case int:
		switch b := y.(type) {
		case int:
			return a == b
		case float64:
			return float64(a) == b
		}
	case float64:
		return isNumber(y) && a == toFloat(y)
	case string:
		b, ok := y.(string)
		if ok && len(a) == len(b) {
			th.step(len(a) / 64)
		}
		return ok && a == b
	case Tuple:
		b, ok := y.(Tuple)
		return ok && th.equalElems(a, b, th.deeper(depth))
	case *List:
		b, ok := y.(*List)
		return ok && th.equalElems(a.elems, b.elems, th.deeper(depth))
	case *Dict:
		b, ok := y.(*Dict)
		if !ok || len(a.keys) != len(b.keys) {
			return false
		}
		depth = th.deeper(depth)
		for i, k := range a.keys {
			other, found := th.dictGet(b, k)
			if !found || !th.equal(a.values[i], other, depth) {
				return false
			}
		}
		return true
	case *StarlarkFunction:
		b, ok := y.(*StarlarkFunction)
		return ok && a == b
	case *Builtin:
		b, ok := y.(*Builtin)
		return ok && a == b
	}
	return false
}

func (th *thread) equalElems(a, b []Value, depth int) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if !th.equal(a[i], b[i], depth) {
			return false
		}
	}
	return true
}

func order[T int | float64 | string](a, b T) int {
	switch {
	case a < b:
		return -1
	case a > b:
		return 1
	}
	return 0
}

// compare orders numbers, strings, bools, lists and tuples.
func (th *thread) compare(x, y Value, depth int) int {
	th.step(1)
	switch a := x.(type) {
	case int:
		if b, ok := y.(int); ok {
			return order(a, b)
		}
		if b, ok := y.(float64); ok {
			return order(float64(a), b)
		}
	case float64:
		if isNumber(y) {
			return order(a, toFloat(y))
		}
	case string:
		if b, ok := y.(string); ok {
			th.step(min(len(a), len(b)) / 64)
			return order(a, b)
		}
	case bool:
		if b, ok := y.(bool); ok {
			rank := map[bool]int{false: 0, true: 1}
			return order(rank[a], rank[b])
		}
	case Tuple:
		if b, ok := y.(Tuple); ok {
			return th.compareElems(a, b, th.deeper(depth))
		}
	case *List:
		if b, ok := y.(*List); ok {
			return th.compareElems(a.elems, b.elems, th.deeper(depth))
		}
	}
	fail("cannot order %s and %s", typeName(x), typeName(y))
	return 0
}

func (th *thread) compareElems(a, b []Value, depth int) int {
	for i := range min(len(a), len(b)) {
		if !th.equal(a[i], b[i], depth) {
			return th.compare(a[i], b[i], depth)
		}
	}
	return order(len(a), len(b))
}

// contains is "needle in haystack".
func (th *thread) contains(haystack, needle Value) bool {
	switch h := haystack.(type) {
	case string:
		n, ok := needle.(string)
		if !ok {
			fail("'in <string>' needs a string on the left, not %s", typeName(needle))
		}
		th.step(len(h) / 64)
		return strings.Contains(h, n)
	case *Dict:
		_, ok := th.dictGet(h, needle)
		return ok
	case *List:
		return th.indexOf(h.elems, needle) >= 0
	case Tuple:
		return th.indexOf(h, needle) >= 0
	}
	fail("%s does not support 'in'", typeName(haystack))
	return false
}

func (th *thread) indexOf(elems []Value, needle Value) int {
	for i, x := range elems {
		if th.equal(x, needle, 0) {
			return i
		}
	}
	return -1
}

// ── Indexing and slicing ───────────────────────────────────────────────

// position resolves a possibly negative index against a length.
func position(index Value, length int) int {
	i, ok := index.(int)
	if !ok {
		fail("index must be an integer, not %s", typeName(index))
	}
	if i < 0 {
		i += length
	}
	if i < 0 || i >= length {
		fail("index %v out of range for length %d", index, length)
	}
	return i
}

func (th *thread) index(x, index Value) Value {
	switch c := x.(type) {
	case *List:
		return c.elems[position(index, len(c.elems))]
	case Tuple:
		return c[position(index, len(c))]
	case string:
		i := position(index, len(c))
		return c[i : i+1]
	case *Dict:
		v, ok := th.dictGet(c, index)
		if !ok {
			fail("key %s not found in dict", th.repr(index))
		}
		return v
	}
	fail("%s is not subscriptable", typeName(x))
	return nil
}

// sliceIndices follows Python's rules for x[lo:hi:stride].
func (th *thread) sliceIndices(length int, lo, hi, stride Value) []int {
	asInt := func(v Value, absent int) int {
		if v == nil {
			return absent
		}
		i, ok := v.(int)
		if !ok {
			fail("slice index must be an integer, not %s", typeName(v))
		}
		return i
	}
	step := asInt(stride, 1)
	if step == 0 {
		fail("slice step cannot be zero")
	}
	// The valid range of positions depends on the direction of travel.
	low, high := 0, length
	if step < 0 {
		low, high = -1, length-1
	}
	clamp := func(v Value, absent int) int {
		if v == nil {
			return absent
		}
		i := asInt(v, 0)
		if i < 0 {
			i += length
		}
		return min(max(i, low), high)
	}
	start, stop := clamp(lo, low), clamp(hi, high)
	if step < 0 {
		start, stop = clamp(lo, high), clamp(hi, low)
	}
	var out []int
	for i := start; step > 0 && i < stop || step < 0 && i > stop; i += step {
		th.step(1)
		out = append(out, i)
		if step > length || step < -length {
			break
		}
	}
	return out
}

func (th *thread) slice(x, lo, hi, stride Value) Value {
	pick := func(elems []Value) []Value {
		indices := th.sliceIndices(len(elems), lo, hi, stride)
		th.alloc(len(indices), sizeElem)
		out := make([]Value, len(indices))
		for i, j := range indices {
			out[i] = elems[j]
		}
		return out
	}
	switch c := x.(type) {
	case *List:
		return &List{elems: pick(c.elems)}
	case Tuple:
		return Tuple(pick(c))
	case string:
		indices := th.sliceIndices(len(c), lo, hi, stride)
		th.alloc(len(indices), sizeByte)
		out := make([]byte, len(indices))
		for i, j := range indices {
			out[i] = c[j]
		}
		return string(out)
	}
	fail("%s cannot be sliced", typeName(x))
	return nil
}
