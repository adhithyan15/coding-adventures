package npm

// Reading the runner's report.
//
// The runner prints TAP version 13.  A test file's own prints are turned into
// comment lines that start "# ", so test code cannot forge a result line, but
// it can print text that looks like a summary.  The real one comes after the
// final top-level plan line, so only the lines after it are trusted for it.
//
//	TAP version 13
//	# anything a test printed            <- ignored
//	    ok 1 - adds                      <- a leaf, one level deep
//	      ---
//	      type: 'test'
//	      ...
//	    1..1                             <- plan of the level above
//	ok 1 - math                          <- the suite holding it
//	1..1                                 <- the top-level plan
//	# tests 1                            <- trusted summary
//
// Lines are split on "\n" only, so a Unicode line separator in a test name
// cannot start a new line.

import (
	"errors"
	"strconv"
	"strings"
)

// nameJoin separates a suite from what it holds in a full test name.
const nameJoin = " > "

// node is one result line, with the results nested under it.
type node struct {
	depth     int
	ok        bool
	name      string
	directive string
	suite     bool
	// yaml are the lines of the diagnostic block, indentation removed.
	yaml     []string
	children []*node
}

// walk visits every result, giving each its full "suite › test" name.
func (r report) walk(visit func(n *node, name string)) {
	var down func(n *node, prefix string)
	down = func(n *node, prefix string) {
		name := n.name
		if prefix != "" {
			name = prefix + nameJoin + n.name
		}
		visit(n, name)
		for _, c := range n.children {
			down(c, name)
		}
	}
	for _, n := range r.top {
		down(n, "")
	}
}

type report struct {
	top   []*node
	after []string // lines after the top-level plan
}

// parseResult reads "ok 3 - name # SKIP" after indentation has been removed.
func parseResult(line string) (ok bool, number int, name, directive string, matched bool) {
	rest, isOK := strings.CutPrefix(line, "ok ")
	if !isOK {
		var isNot bool
		if rest, isNot = strings.CutPrefix(line, "not ok "); !isNot {
			return false, 0, "", "", false
		}
	}
	digits, text, found := strings.Cut(rest, " - ")
	n, err := strconv.Atoi(digits)
	if !found || err != nil {
		return false, 0, "", "", false
	}
	// An escaped "\#" belongs to the name; a bare "#" starts a directive.
	var b strings.Builder
	for i := 0; i < len(text); i++ {
		switch {
		case text[i] == '\\' && i+1 < len(text):
			i++
			b.WriteByte(text[i])
		case text[i] == '#':
			return isOK, n, strings.TrimSpace(b.String()), strings.TrimSpace(text[i+1:]), true
		default:
			b.WriteByte(text[i])
		}
	}
	return isOK, n, b.String(), "", true
}

func indentOf(line string) int { return len(line) - len(strings.TrimLeft(line, " ")) }

// parseReport reads the whole output.  Anything unexpected is an error.
func parseReport(out string) (report, error) {
	var rep report
	lines := strings.Split(strings.ReplaceAll(out, "\r\n", "\n"), "\n")
	if lines[0] != "TAP version 13" {
		return rep, errors.New("the output does not start with a TAP version 13 header")
	}
	var pending []*node
	planned := map[int]int{}  // depth -> count promised by the last plan line
	siblings := map[int]int{} // depth -> results seen at it under one parent
	for i := 1; i < len(lines); i++ {
		line := lines[i]
		depth := indentOf(line)
		body := line[depth:]
		if body == "" || strings.HasPrefix(body, "#") {
			continue
		}
		if count, isPlan := strings.CutPrefix(body, "1.."); isPlan {
			n, err := strconv.Atoi(count)
			if err != nil || depth%4 != 0 {
				return rep, errors.New("a plan line is malformed")
			}
			if depth > 0 {
				planned[depth] = n
				continue
			}
			if len(pending) != n {
				return rep, errors.New("the plan promises " + count + " results and " + strconv.Itoa(len(pending)) + " were reported")
			}
			for _, p := range pending {
				if p.depth != 0 {
					return rep, errors.New("a nested result has no parent")
				}
			}
			rep.top, rep.after = pending, lines[i+1:]
			return rep, nil
		}
		ok, number, name, directive, matched := parseResult(body)
		if !matched || depth%4 != 0 {
			return rep, errors.New("unrecognised line " + strconv.Quote(clip(line)))
		}
		cur := &node{depth: depth, ok: ok, name: name, directive: directive}
		// The results one level deeper are this one's children.
		cut := len(pending)
		for cut > 0 && pending[cut-1].depth > depth {
			cut--
		}
		cur.children = append(cur.children, pending[cut:]...)
		pending = pending[:cut]
		want, has := planned[depth+4]
		switch {
		case has && want != len(cur.children):
			return rep, errors.New("a nested plan does not match its results")
		case !has && len(cur.children) > 0:
			return rep, errors.New("nested results have no plan")
		}
		delete(planned, depth+4)
		// Numbering restarts at each level and must have no gaps.
		// The results below this one are now its own, so their counts end.
		for d := range siblings {
			if d > depth {
				delete(siblings, d)
			}
		}
		if number != siblings[depth]+1 {
			return rep, errors.New("result numbers are out of order")
		}
		siblings[depth]++
		// The YAML block that follows says whether this is a suite.  Its
		// closing "..." is at the same indentation as its opening "---", and
		// anything a message contains is indented further.
		pad := strings.Repeat(" ", depth+2)
		if i+1 < len(lines) && lines[i+1] == pad+"---" {
			j := i + 2
			for ; j < len(lines) && lines[j] != pad+"..."; j++ {
				if lines[j] == pad+"type: 'suite'" {
					cur.suite = true
				}
				cur.yaml = append(cur.yaml, strings.TrimPrefix(lines[j], pad))
			}
			if j == len(lines) {
				return rep, errors.New("an unterminated diagnostic block")
			}
			i = j
		}
		pending = append(pending, cur)
	}
	return rep, errors.New("there is no top-level plan")
}

func clip(s string) string {
	if len(s) > 200 {
		return s[:200]
	}
	return s
}

// summary reads the "# name count" line after the plan.
func summary(after []string, name string) (int, error) {
	found, value := 0, 0
	for _, l := range after {
		rest, ok := strings.CutPrefix(l, "# "+name+" ")
		if !ok {
			continue
		}
		n, err := strconv.Atoi(rest)
		if err != nil {
			continue
		}
		found, value = found+1, n
	}
	if found != 1 {
		return 0, errors.New("the summary has no single " + name + " count")
	}
	return value, nil
}
