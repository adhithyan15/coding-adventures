// methods.go -- the methods of list, dict and string.
//
// A method is a builtin bound to its receiver, so "f = xs.append; f(1)" works.
// The tables below are the complete list: any other attribute is an error.
package starlarkvm

import (
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"
)

type method[R any] struct {
	sig  signature
	body func(th *thread, recv R, v []Value, given []bool) Value
}

func bind[R any](table map[string]method[R], recv R, name string) (*Builtin, bool) {
	m, ok := table[name]
	if !ok {
		return nil, false
	}
	return plain(name, m.sig, func(th *thread, v []Value, given []bool) Value {
		return m.body(th, recv, v, given)
	}), true
}

// method finds the named method of x, bound to it.
func (th *thread) method(x Value, name string) (*Builtin, bool) {
	b, ok := th.lookupMethod(x, name)
	if ok {
		// A bound method is a new object, and a program can keep it.
		th.alloc(1, sizeEntry)
		b.recv = x
	}
	return b, ok
}

func (th *thread) lookupMethod(x Value, name string) (*Builtin, bool) {
	switch x := x.(type) {
	case *List:
		return bind(listMethods, x, name)
	case *Dict:
		// update takes any keyword names, so it has no fixed signature.
		if name == "update" {
			return th.dictUpdateMethod(x), true
		}
		return bind(dictMethods, x, name)
	case string:
		// format takes any keyword names, so it has no fixed signature.
		if name == "format" {
			return &Builtin{name: name, fn: func(th *thread, args []Value, kwargs []kwarg) Value {
				return th.format(x, args, kwargs)
			}}, true
		}
		return bind(stringMethods, x, name)
	}
	return nil, false
}

func (th *thread) attribute(x Value, name string) Value {
	m, ok := th.method(x, name)
	if !ok {
		fail("%s has no field or method %s", typeName(x), name)
	}
	return m
}

var listMethods, dictMethods, stringMethods = buildListMethods(), buildDictMethods(), buildStringMethods()

// clampIndex resolves an optional, possibly negative, position in [0, n].
func clampIndex(v Value, given bool, n, absent int) int {
	if !given || v == nil {
		return absent
	}
	i := wantInt("index", v)
	if i < 0 {
		i += n
	}
	return min(max(i, 0), n)
}

func buildListMethods() map[string]method[*List] {
	return map[string]method[*List]{
		"append": {sig(1, "x"), func(th *thread, l *List, v []Value, _ []bool) Value {
			l.mutate()
			th.alloc(1, sizeElem)
			l.elems = append(l.elems, v[0])
			return nil
		}},
		"extend": {sig(1, "x"), func(th *thread, l *List, v []Value, _ []bool) Value {
			items := th.elements(v[0])
			l.mutate()
			l.elems = append(l.elems, items...)
			return nil
		}},
		"insert": {sig(2, "index", "x"), func(th *thread, l *List, v []Value, _ []bool) Value {
			l.mutate()
			th.alloc(1, sizeElem)
			th.step(len(l.elems))
			i := clampIndex(v[0], true, len(l.elems), 0)
			l.elems = slices.Insert(l.elems, i, v[1])
			return nil
		}},
		"remove": {sig(1, "x"), func(th *thread, l *List, v []Value, _ []bool) Value {
			i := th.indexOf(l.elems, v[0])
			if i < 0 {
				fail("remove: %s not found in list", th.repr(v[0]))
			}
			l.mutate()
			th.step(len(l.elems) - i) // everything after i moves down
			l.elems = slices.Delete(l.elems, i, i+1)
			return nil
		}},
		"pop": {sig(0, "index"), func(th *thread, l *List, v []Value, given []bool) Value {
			index := Value(-1)
			if given[0] {
				index = v[0]
			}
			i := position(index, len(l.elems))
			l.mutate()
			th.step(len(l.elems) - i)
			x := l.elems[i]
			l.elems = slices.Delete(l.elems, i, i+1)
			return x
		}},
		"index": {sig(1, "x", "start", "end"), func(th *thread, l *List, v []Value, given []bool) Value {
			n := len(l.elems)
			start, end := clampIndex(v[1], given[1], n, 0), clampIndex(v[2], given[2], n, n)
			if i := th.indexOf(l.elems[start:max(start, end)], v[0]); i >= 0 {
				return start + i
			}
			fail("index: %s not found in list", th.repr(v[0]))
			return nil
		}},
		"clear": {sig(0), func(th *thread, l *List, _ []Value, _ []bool) Value {
			l.mutate()
			l.elems = nil
			return nil
		}},
	}
}

// updateFrom implements dict(...) and dict.update(...): an optional dict or
// iterable of pairs, then keyword entries.
func (th *thread) updateFrom(name string, d *Dict, args []Value, kwargs []kwarg) {
	if len(args) > 1 {
		fail("%s() takes at most one positional argument", name)
	}
	d.mutate()
	if len(args) == 1 {
		if other, ok := args[0].(*Dict); ok {
			th.dictUpdate(d, other)
		} else {
			for _, item := range th.elements(args[0]) {
				pair := th.elements(item)
				if len(pair) != 2 {
					fail("%s() needs pairs, got a sequence of %d", name, len(pair))
				}
				th.dictSet(d, pair[0], pair[1])
			}
		}
	}
	for _, kw := range kwargs {
		th.dictSet(d, kw.name, kw.value)
	}
}

func buildDictMethods() map[string]method[*Dict] {
	column := func(pick func(d *Dict, i int) Value) method[*Dict] {
		return method[*Dict]{sig(0), func(th *thread, d *Dict, _ []Value, _ []bool) Value {
			th.alloc(len(d.keys), 3*sizeElem)
			th.step(len(d.keys))
			out := make([]Value, len(d.keys))
			for i := range d.keys {
				out[i] = pick(d, i)
			}
			return &List{elems: out}
		}}
	}
	return map[string]method[*Dict]{
		"keys":   column(func(d *Dict, i int) Value { return d.keys[i] }),
		"values": column(func(d *Dict, i int) Value { return d.values[i] }),
		"items":  column(func(d *Dict, i int) Value { return Tuple{d.keys[i], d.values[i]} }),
		"get": {sig(1, "key", "default"), func(th *thread, d *Dict, v []Value, _ []bool) Value {
			if x, ok := th.dictGet(d, v[0]); ok {
				return x
			}
			return v[1] // None when no default was given
		}},
		"pop": {sig(1, "key", "default"), func(th *thread, d *Dict, v []Value, given []bool) Value {
			if x, ok := th.dictDelete(d, v[0]); ok {
				return x
			}
			if !given[1] {
				fail("pop: key %s not found in dict", th.repr(v[0]))
			}
			return v[1]
		}},
		"popitem": {sig(0), func(th *thread, d *Dict, _ []Value, _ []bool) Value {
			if len(d.keys) == 0 {
				fail("popitem: dict is empty")
			}
			key := d.keys[0]
			value, _ := th.dictDelete(d, key)
			return Tuple{key, value}
		}},
		"setdefault": {sig(1, "key", "default"), func(th *thread, d *Dict, v []Value, _ []bool) Value {
			if x, ok := th.dictGet(d, v[0]); ok {
				return x
			}
			th.dictSet(d, v[0], v[1])
			return v[1]
		}},
		"clear": {sig(0), func(th *thread, d *Dict, _ []Value, _ []bool) Value {
			d.mutate()
			d.keys, d.values, d.index = nil, nil, map[string]int{}
			return nil
		}},
	}
}

// dictUpdateMethod is dict.update bound to d.
func (th *thread) dictUpdateMethod(d *Dict) *Builtin {
	return &Builtin{name: "update", fn: func(th *thread, args []Value, kwargs []kwarg) Value {
		th.updateFrom("update", d, args, kwargs)
		return nil
	}}
}

// text is a string method; every one first pays for reading its receiver.
func text(s signature, body func(th *thread, s string, v []Value, given []bool) Value) method[string] {
	return method[string]{s, func(th *thread, recv string, v []Value, given []bool) Value {
		th.step(len(recv) / 64)
		th.alloc(len(recv), sizeByte)
		return body(th, recv, v, given)
	}}
}

// stringList wraps Go strings as a list. The caller has paid for it.
func stringList(parts []string) *List {
	out := make([]Value, len(parts))
	for i, p := range parts {
		out[i] = p
	}
	return &List{elems: out}
}

// optionalChars is the argument of strip and friends: absent or None means
// white space.
func optionalChars(fn string, v Value) (string, bool) {
	if v == nil {
		return "", false
	}
	return wantString(fn, v), true
}

func trimmer(name string, left, right bool) method[string] {
	return text(sig(0, "chars"), func(th *thread, s string, v []Value, _ []bool) Value {
		chars, ok := optionalChars(name, v[0])
		match := unicode.IsSpace
		if ok {
			// A set keeps this linear however long the argument is.
			th.step(len(chars))
			set := map[rune]bool{}
			for _, r := range chars {
				set[r] = true
			}
			match = func(r rune) bool { return set[r] }
		}
		if left {
			s = strings.TrimLeftFunc(s, match)
		}
		if right {
			s = strings.TrimRightFunc(s, match)
		}
		return s
	})
}

// search is find, rfind, index, rindex and count: a substring looked for
// within s[start:end].
func search(name string, result func(window, sub string, start int) Value) method[string] {
	return text(sig(1, "sub", "start", "end"), func(th *thread, s string, v []Value, given []bool) Value {
		sub := wantString(name, v[0])
		start := clampIndex(v[1], given[1], len(s), 0)
		end := clampIndex(v[2], given[2], len(s), len(s))
		return result(s[start:max(start, end)], sub, start)
	})
}

func found(name string, i, start int, required bool) Value {
	if i >= 0 {
		return start + i
	}
	if required {
		fail("%s: substring not found", name)
	}
	return -1
}

// affix is startswith and endswith; the argument is a string or a tuple of them.
func affix(name string, has func(s, part string) bool) method[string] {
	return text(sig(1, "affix", "start", "end"), func(th *thread, s string, v []Value, given []bool) Value {
		start := clampIndex(v[1], given[1], len(s), 0)
		end := clampIndex(v[2], given[2], len(s), len(s))
		window := s[start:max(start, end)]
		options, ok := v[0].(Tuple)
		if !ok {
			options = Tuple{v[0]}
		}
		for _, o := range options {
			th.step(1)
			if has(window, wantString(name, o)) {
				return true
			}
		}
		return false
	})
}

func split(name string, fromRight bool) method[string] {
	return text(sig(0, "sep", "maxsplit"), func(th *thread, s string, v []Value, given []bool) Value {
		limit := -1
		if given[1] {
			limit = wantInt(name+"(maxsplit=)", v[1])
		}
		sep, ok := optionalChars(name, v[0])
		if ok && sep == "" {
			fail("%s: empty separator", name)
		}
		// Count first and pay, so that a refused call has not already made
		// the parts.
		count := 0
		switch {
		case !ok:
			count = countFields(s)
		default:
			count = strings.Count(s, sep) + 1
		}
		// From the left, a limit bounds how many are made; from the right
		// every one is made before the leftmost are joined again.
		if limit >= 0 && !fromRight {
			count = min(count, addInt(limit, 1))
		}
		th.alloc(count, 2*sizeElem)
		var parts []string
		switch {
		case !ok:
			parts = splitSpace(s, limit, fromRight)
		case limit < 0:
			parts = strings.Split(s, sep)
		case !fromRight:
			parts = strings.SplitN(s, sep, addInt(limit, 1))
		default:
			parts = strings.Split(s, sep)
			if extra := len(parts) - limit - 1; extra > 0 {
				parts = append([]string{strings.Join(parts[:extra+1], sep)}, parts[extra+1:]...)
			}
		}
		return stringList(parts)
	})
}

// countFields is len(strings.Fields(s)) without building them.
func countFields(s string) (n int) {
	inField := false
	for _, r := range s {
		space := unicode.IsSpace(r)
		if !space && !inField {
			n++
		}
		inField = !space
	}
	return n
}

// splitSpace splits on runs of white space, at most limit times.
func splitSpace(s string, limit int, fromRight bool) []string {
	fields := strings.Fields(s)
	if limit < 0 || len(fields) <= limit {
		return fields
	}
	if !fromRight {
		rest := strings.TrimLeftFunc(s, unicode.IsSpace)
		for range limit {
			rest = strings.TrimLeftFunc(rest[strings.IndexFunc(rest, unicode.IsSpace):], unicode.IsSpace)
		}
		return append(fields[:limit:limit], rest)
	}
	rest := strings.TrimRightFunc(s, unicode.IsSpace)
	for range limit {
		rest = strings.TrimRightFunc(rest[:strings.LastIndexFunc(rest, unicode.IsSpace)], unicode.IsSpace)
	}
	return append([]string{rest}, fields[len(fields)-limit:]...)
}

func partition(name string, fromRight bool) method[string] {
	return text(sig(1, "sep"), func(th *thread, s string, v []Value, _ []bool) Value {
		sep := wantString(name, v[0])
		if sep == "" {
			fail("%s: empty separator", name)
		}
		i := strings.Index(s, sep)
		if fromRight {
			i = strings.LastIndex(s, sep)
		}
		switch {
		case i >= 0:
			return Tuple{s[:i], sep, s[i+len(sep):]}
		case fromRight:
			return Tuple{"", "", s}
		}
		return Tuple{s, "", ""}
	})
}

// classify is an is...() predicate: at least one rune must qualify, and every
// rune that counts must satisfy the test.
func classify(counts, ok func(rune) bool) method[string] {
	return text(sig(0), func(th *thread, s string, _ []Value, _ []bool) Value {
		seen := false
		for _, r := range s {
			if !counts(r) {
				continue
			}
			if !ok(r) {
				return false
			}
			seen = true
		}
		return seen
	})
}

func convertText(f func(string) string) method[string] {
	return text(sig(0), func(th *thread, s string, _ []Value, _ []bool) Value {
		th.alloc(len(s), 4)
		return f(s)
	})
}

func isCased(r rune) bool { return unicode.IsUpper(r) || unicode.IsLower(r) || unicode.IsTitle(r) }

// titleCase upper-cases the first letter of each word and lowers the rest.
func titleCase(s string) string {
	inWord := false
	return strings.Map(func(r rune) rune {
		if inWord {
			inWord = isCased(r)
			return unicode.ToLower(r)
		}
		inWord = isCased(r)
		return unicode.ToTitle(r)
	}, s)
}

func buildStringMethods() map[string]method[string] {
	all := func(rune) bool { return true }
	return map[string]method[string]{
		"upper": convertText(strings.ToUpper),
		"lower": convertText(strings.ToLower),
		"title": convertText(titleCase),
		"capitalize": convertText(func(s string) string {
			if s == "" {
				return s
			}
			// The size comes from decoding: an invalid byte is one byte long,
			// though the rune that stands for it encodes in three.
			r, size := utf8.DecodeRuneInString(s)
			return string(unicode.ToTitle(r)) + strings.ToLower(s[size:])
		}),
		"strip":  trimmer("strip", true, true),
		"lstrip": trimmer("lstrip", true, false),
		"rstrip": trimmer("rstrip", false, true),
		"find":   search("find", func(w, sub string, start int) Value { return found("find", strings.Index(w, sub), start, false) }),
		"rfind": search("rfind", func(w, sub string, start int) Value {
			return found("rfind", strings.LastIndex(w, sub), start, false)
		}),
		"index": search("index", func(w, sub string, start int) Value { return found("index", strings.Index(w, sub), start, true) }),
		"rindex": search("rindex", func(w, sub string, start int) Value {
			return found("rindex", strings.LastIndex(w, sub), start, true)
		}),
		"count":      search("count", func(w, sub string, _ int) Value { return strings.Count(w, sub) }),
		"startswith": affix("startswith", strings.HasPrefix),
		"endswith":   affix("endswith", strings.HasSuffix),
		"split":      split("split", false),
		"rsplit":     split("rsplit", true),
		"partition":  partition("partition", false),
		"rpartition": partition("rpartition", true),
		"splitlines": text(sig(0, "keepends"), func(th *thread, s string, v []Value, _ []bool) Value {
			keep := truth(v[0])
			count := strings.Count(s, "\n")
			if s != "" && !strings.HasSuffix(s, "\n") {
				count++
			}
			th.alloc(count, 2*sizeElem)
			lines := make([]string, 0, count)
			for s != "" {
				end := strings.IndexByte(s, '\n') + 1
				if end == 0 {
					end = len(s)
				}
				line := s[:end]
				if !keep {
					line = strings.TrimSuffix(strings.TrimSuffix(line, "\n"), "\r")
				}
				lines, s = append(lines, line), s[end:]
			}
			return stringList(lines)
		}),
		"removeprefix": text(sig(1, "prefix"), func(th *thread, s string, v []Value, _ []bool) Value {
			return strings.TrimPrefix(s, wantString("removeprefix", v[0]))
		}),
		"removesuffix": text(sig(1, "suffix"), func(th *thread, s string, v []Value, _ []bool) Value {
			return strings.TrimSuffix(s, wantString("removesuffix", v[0]))
		}),
		"replace": text(sig(2, "old", "new", "count"), func(th *thread, s string, v []Value, given []bool) Value {
			old, fresh := wantString("replace", v[0]), wantString("replace", v[1])
			count := -1
			if given[2] {
				count = wantInt("replace(count=)", v[2])
			}
			matches := strings.Count(s, old)
			if count >= 0 {
				matches = min(matches, count)
			}
			th.alloc(matches, max(len(fresh), 1))
			return strings.Replace(s, old, fresh, count)
		}),
		"join": text(sig(1, "elements"), func(th *thread, sep string, v []Value, _ []bool) Value {
			w := &writer{th: th}
			for i, x := range th.elements(v[0]) {
				if i > 0 {
					w.add(sep)
				}
				w.add(wantString("join", x))
			}
			return w.out.String()
		}),
		"elems": text(sig(0), func(th *thread, s string, _ []Value, _ []bool) Value {
			th.alloc(len(s), 2*sizeElem)
			out := make([]Value, len(s))
			for i := range len(s) {
				out[i] = s[i : i+1]
			}
			return &List{elems: out}
		}),
		"isalpha": classify(all, unicode.IsLetter),
		"isdigit": classify(all, unicode.IsDigit),
		"isalnum": classify(all, func(r rune) bool { return unicode.IsLetter(r) || unicode.IsDigit(r) }),
		"isspace": classify(all, unicode.IsSpace),
		"islower": classify(isCased, unicode.IsLower),
		"isupper": classify(isCased, unicode.IsUpper),
		"istitle": text(sig(0), func(th *thread, s string, _ []Value, _ []bool) Value {
			return strings.ContainsFunc(s, isCased) && titleCase(s) == s
		}),
	}
}
