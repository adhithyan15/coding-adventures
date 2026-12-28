// format.go -- str(), repr(), %-formatting and str.format().
package starlarkvm

import (
	"fmt"
	"math"
	"strconv"
	"strings"
)

// writer builds a string while charging for it, so printing a structure that
// shares itself many times over stops at a limit instead of exhausting memory.
type writer struct {
	th  *thread
	out strings.Builder
}

func (w *writer) add(s string) {
	w.th.alloc(len(s), sizeByte)
	w.out.WriteString(s)
}

// str is what str() and print() show: strings bare, everything else as repr.
func (th *thread) str(v Value) string {
	if s, ok := v.(string); ok {
		return s
	}
	return th.repr(v)
}

func (th *thread) repr(v Value) string {
	w := &writer{th: th}
	w.value(v, 0)
	return w.out.String()
}

func (w *writer) value(v Value, depth int) {
	w.th.step(1)
	switch v := v.(type) {
	case nil:
		w.add("None")
	case bool:
		if v {
			w.add("True")
		} else {
			w.add("False")
		}
	case int:
		w.add(strconv.Itoa(v))
	case float64:
		w.add(formatFloat(v))
	case string:
		w.th.alloc(len(v), 4) // quoting can grow the text
		w.add(strconv.Quote(v))
	case Tuple:
		w.add("(")
		w.sequence(v, w.th.deeper(depth))
		if len(v) == 1 {
			w.add(",")
		}
		w.add(")")
	case *List:
		w.add("[")
		w.sequence(v.elems, w.th.deeper(depth))
		w.add("]")
	case *Dict:
		depth = w.th.deeper(depth)
		w.add("{")
		for i, k := range v.keys {
			if i > 0 {
				w.add(", ")
			}
			w.value(k, depth)
			w.add(": ")
			w.value(v.values[i], depth)
		}
		w.add("}")
	case *StarlarkFunction:
		w.add("<function " + v.Name + ">")
	case *Builtin:
		w.add("<built-in function " + v.name + ">")
	default:
		fail("internal value of type %T", v)
	}
}

func (w *writer) sequence(elems []Value, depth int) {
	for i, x := range elems {
		if i > 0 {
			w.add(", ")
		}
		w.value(x, depth)
	}
}

func formatFloat(f float64) string {
	switch {
	case math.IsInf(f, 1):
		return "+inf"
	case math.IsInf(f, -1):
		return "-inf"
	case math.IsNaN(f):
		return "nan"
	}
	s := strconv.FormatFloat(f, 'g', -1, 64)
	if !strings.ContainsAny(s, ".e") {
		s += ".0"
	}
	return s
}

// percent implements "format" % args.
//
//	%s str   %r repr   %d %i integer   %x %X %o integer in that base
//	%f %e %g float     %% a percent sign     %(name)s from a dict
func (th *thread) percent(format string, arg Value) string {
	th.step(len(format) / 64)
	args, isTuple := arg.(Tuple)
	if !isTuple {
		args = Tuple{arg}
	}
	w := &writer{th: th}
	used, named := 0, false
	for {
		i := strings.IndexByte(format, '%')
		if i < 0 {
			w.add(format)
			break
		}
		w.add(format[:i])
		format = format[i+1:]
		var value Value
		verbless := strings.HasPrefix(format, "%")
		if strings.HasPrefix(format, "(") {
			end := strings.IndexByte(format, ')')
			d, ok := arg.(*Dict)
			if end < 0 || !ok {
				fail("%%(name) formatting needs a closing parenthesis and a dict argument")
			}
			if value, ok = th.dictGet(d, format[1:end]); !ok {
				fail("format dict has no key %q", format[1:end])
			}
			format, named = format[end+1:], true
		}
		if format == "" {
			fail("incomplete format")
		}
		verb := format[0]
		format = format[1:]
		if verb == '%' && verbless {
			w.add("%")
			continue
		}
		if !strings.ContainsRune("srdixXofeg", rune(verb)) {
			fail("unsupported format verb %%%c", verb)
		}
		if !named {
			if used >= len(args) {
				fail("not enough arguments for format string")
			}
			value = args[used]
			used++
		}
		switch verb {
		case 's':
			w.add(th.str(value))
		case 'r':
			w.add(th.repr(value))
		case 'f', 'e', 'g':
			w.add(fmt.Sprintf("%"+string(verb), toFloat(value)))
		default:
			n, ok := value.(int)
			if !ok {
				if f, isFloat := value.(float64); isFloat && (verb == 'd' || verb == 'i') {
					n = floatToInt(f)
				} else {
					fail("%%%c needs an integer, not %s", verb, typeName(value))
				}
			}
			goVerb := string(verb)
			if verb == 'i' {
				goVerb = "d"
			}
			w.add(fmt.Sprintf("%"+goVerb, n))
		}
	}
	if !named && used < len(args) {
		if _, isDict := arg.(*Dict); !isDict || isTuple {
			fail("not all arguments converted during string formatting")
		}
	}
	return w.out.String()
}

// format implements str.format: {} {0} {name} !s !r {{ }}.  Format
// specifications after ":" are not part of Starlark and are refused.
func (th *thread) format(format string, args []Value, kwargs []kwarg) string {
	// The format string is read however little it writes, so pay for it.
	th.step(len(format) / 64)
	w := &writer{th: th}
	auto, manual := 0, false
	var named map[string]Value // the keyword arguments, built once
	for i := 0; i < len(format); i++ {
		c := format[i]
		if c != '{' && c != '}' {
			j := strings.IndexAny(format[i:], "{}")
			if j < 0 {
				j = len(format) - i
			}
			w.add(format[i : i+j])
			i += j - 1
			continue
		}
		if i+1 < len(format) && format[i+1] == c {
			w.add(format[i : i+1])
			i++
			continue
		}
		end := strings.IndexByte(format[i:], '}')
		if c == '}' || end < 0 {
			fail("unmatched %q in format string", c)
		}
		field, conversion, converted := strings.Cut(format[i+1:i+end], "!")
		i += end
		if converted && conversion != "r" && conversion != "s" {
			fail("unsupported format conversion !%s", conversion)
		}
		th.step(1)
		if strings.ContainsAny(field, ":.[{") {
			fail("unsupported format field {%s}", field)
		}
		var value Value
		index, err := strconv.Atoi(field)
		switch {
		case field == "":
			if manual {
				fail("cannot mix {} and numbered fields")
			}
			index, auto = auto, auto+1
		case err == nil:
			if auto > 0 {
				fail("cannot mix {} and numbered fields")
			}
			manual = true
		}
		if field == "" || err == nil {
			if index < 0 || index >= len(args) {
				fail("format string refers to missing argument %d", index)
			}
			value = args[index]
		} else {
			if named == nil {
				th.alloc(len(kwargs), sizeEntry)
				th.step(len(kwargs))
				named = make(map[string]Value, len(kwargs))
				for _, kw := range kwargs {
					th.step(len(kw.name) / 64) // hashed
					named[kw.name] = kw.value
				}
			}
			found, ok := named[field]
			if !ok {
				fail("format string refers to missing argument %q", field)
			}
			value = found
		}
		if conversion == "r" {
			w.add(th.repr(value))
		} else {
			w.add(th.str(value))
		}
	}
	return w.out.String()
}
