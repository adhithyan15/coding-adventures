package starlarkvm

import (
	"sort"
	"strings"
	"testing"
)

// Wall-clock time per step cannot be asserted: it depends on the machine and
// the scheduler. What can be checked, for every builtin, method and operator,
// is the property that bounds it: a call that SUCCEEDS, and so can be repeated
// in a loop, has been charged in proportion to what it had to read. Both
// budgets are bounded, so the total work is. (A call that fails ends the
// program, so it cannot be repeated.)
//
// The tables are walked, so a new builtin or method is covered by being added.
func TestSuccessfulCallsAreChargedForWhatTheyRead(t *testing.T) {
	const n = 1 << 13
	newValues := func(th *thread) map[string]Value {
		list := make([]Value, n)
		d := newDict()
		for i := range list {
			list[i] = 1
		}
		for i := range n {
			th.dictSet(d, i, i)
		}
		return map[string]Value{
			"letters": strings.Repeat("a", n), "digits": strings.Repeat("0", n) + "1",
			"spaces": strings.Repeat(" ", n), "braces": strings.Repeat("{{", n/2),
			"list": &List{elems: list}, "tuple": Tuple(list), "dict": d,
		}
	}
	names := []string{"letters", "digits", "spaces", "braces", "list", "tuple", "dict"}
	// These look only at the type, the length or one element, whatever the size.
	constant := map[string]bool{
		"len": true, "type": true, "bool": true, "str string": true,
		// Lists and dicts are emptied or changed at one end without a walk.
		"list.clear": true, "dict.clear": true, "list.append": true, "dict.get": true,
		"dict.setdefault": true, "dict.pop": true,
		// pop() takes the last element; index(1) finds it first.
		"list.pop": true, "list.index": true,
		// update() with nothing to add.
		"dict.update": true,
	}
	// With the receiver "a" these stop at once on a longer argument, or do
	// not look at it. Their reading of a big receiver is checked below.
	for _, name := range strings.Fields("count endswith find format partition removeprefix removesuffix rfind rpartition rsplit split splitlines startswith") {
		constant["string."+name+" (argument)"] = true
	}

	var checked int
	check := func(label, big string, key string, call func(th *thread, v map[string]Value)) {
		th := &thread{limits: DefaultLimits()}
		th.limits.MaxAllocBytes = 1 << 30
		values := newValues(th)
		th.steps, th.allocated = 0, 0
		if guard(func() { call(th, values) }) != nil {
			return
		}
		checked++
		if !constant[key] && !constant[strings.TrimSuffix(key, " (argument)")] && th.steps*64+th.allocated < n/2 {
			t.Errorf("%s reading %s cost only %d steps and %d bytes", label, big, th.steps, th.allocated)
		}
	}
	sorted := func(m []string) []string { sort.Strings(m); return m }
	var builtins []string
	for name := range universe {
		builtins = append(builtins, name)
	}
	for _, big := range names {
		for _, name := range sorted(builtins) {
			key := name
			if name == "str" && big != "list" && big != "tuple" && big != "dict" {
				key = "str string" // a string is returned as it is
			}
			check(name, big, key, func(th *thread, v map[string]Value) { universe[name].fn(th, []Value{v[big]}, nil) })
		}
		// Methods: the big value as receiver, and as the argument.
		receivers := []Value{"a", &List{elems: []Value{1}}, newDict()}
		for _, small := range receivers {
			kind := typeName(small)
			for _, method := range sorted(methodNames(small)) {
				check(kind+"."+method, big+" (argument)", kind+"."+method+" (argument)", func(th *thread, v map[string]Value) {
					m, _ := th.method(small, method)
					m.fn(th, []Value{v[big]}, nil)
				})
			}
		}
		for _, method := range sorted(methodNames(newValues(&thread{limits: DefaultLimits()})[big])) {
			kind := typeName(newValues(&thread{limits: DefaultLimits()})[big])
			for _, args := range [][]Value{nil, {"a"}, {1}} {
				check(kind+"."+method, big+" (receiver)", kind+"."+method, func(th *thread, v map[string]Value) {
					m, _ := th.method(v[big], method)
					m.fn(th, args, nil)
				})
			}
		}
		for _, op := range []string{"==", "<", "in", "+", "%", "|"} {
			key := op
			if op == "in" && big == "dict" {
				key = "len" // a hashed lookup
			}
			check("big "+op+" big", big, key, func(th *thread, v map[string]Value) {
				left, right := v[big], newValues(&thread{limits: DefaultLimits()})[big]
				if op == "in" {
					left = "zz"
				}
				th.binary(op, left, right)
			})
		}
	}
	if checked < 150 {
		t.Errorf("only %d calls succeeded: the arguments no longer reach the code", checked)
	}
	t.Logf("%d successful calls checked", checked)
}

func methodNames(x Value) (names []string) {
	switch x.(type) {
	case string:
		for name := range stringMethods {
			names = append(names, name)
		}
		names = append(names, "format")
	case *List:
		for name := range listMethods {
			names = append(names, name)
		}
	case *Dict:
		for name := range dictMethods {
			names = append(names, name)
		}
		names = append(names, "update")
	}
	return names
}
