package pilot

// The Go reducer for the package change log: KILN07's `kiln-change/1` shards,
// with the `@actions:action:<name>` keys of KILN22 section 3.4.  It must agree
// with code/programs/go/kiln/ci/change_shards.py byte for byte; the vectors in
// testdata/replay-vectors.json are generated from that file and checked by
// both.
//
// A shard is a list of changes to keys.  Each change names the changes it
// replaces, so every key's history is a small graph, and its value is the one
// change nothing replaces:
//
//	a  <- b  <- d        unit: tip is d
//	  \- c  <-/          (d names both b and c, which settles the fork)

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf8"
)

// Limits shared with the Python reducer.
const (
	maxShards     = 4096
	maxShard      = 1 << 20
	maxHistory    = 16 << 20
	maxList       = 4096
	actionPrefix  = "@actions:action:"
	filePrefix    = "@file:"
	recordsPrefix = "pilot/"
	recipeKey     = "@recipe"
)

var (
	hexName    = regexp.MustCompile(`^[0-9a-f]{64}$`)
	plainName  = regexp.MustCompile(`^[A-Za-z0-9_][A-Za-z0-9_.-]*$`)
	actionName = regexp.MustCompile(`^[A-Za-z0-9_][A-Za-z0-9_.-]*(:[A-Za-z0-9_][A-Za-z0-9_.-]*)?$`)
	globName   = regexp.MustCompile(`^[A-Za-z0-9_.*?-]+$`)
	toolName   = regexp.MustCompile(`^[A-Za-z_][A-Za-z0-9_-]*$`)
)

// State is a replayed log: the value of each key with a single tip, every
// key's tips, and one digest of all the shards read.
type State struct {
	Values  map[string]any      `json:"values"`
	Heads   map[string][]string `json:"heads"`
	History string              `json:"history"`
}

func sum(data []byte) string {
	h := sha256.Sum256(data)
	return hex.EncodeToString(h[:])
}

// canonical writes a decoded JSON value the way Python writes it with sorted
// keys, no spaces and non-ASCII kept: that is the identity of a change.
func canonical(value any) []byte {
	var b bytes.Buffer
	writeCanonical(&b, value)
	return b.Bytes()
}

func writeCanonical(b *bytes.Buffer, value any) {
	switch v := value.(type) {
	case nil:
		b.WriteString("null")
	case bool:
		b.WriteString(strconv.FormatBool(v))
	case json.Number:
		b.WriteString(v.String())
	case string:
		writeString(b, v)
	case []any:
		b.WriteByte('[')
		for i, x := range v {
			if i > 0 {
				b.WriteByte(',')
			}
			writeCanonical(b, x)
		}
		b.WriteByte(']')
	case map[string]any:
		keys := make([]string, 0, len(v))
		for k := range v {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		b.WriteByte('{')
		for i, k := range keys {
			if i > 0 {
				b.WriteByte(',')
			}
			writeString(b, k)
			b.WriteByte(':')
			writeCanonical(b, v[k])
		}
		b.WriteByte('}')
	}
}

func writeString(b *bytes.Buffer, s string) {
	const digits = "0123456789abcdef"
	b.WriteByte('"')
	for _, r := range s {
		switch r {
		case '"', '\\':
			b.WriteByte('\\')
			b.WriteRune(r)
		case '\b':
			b.WriteString(`\b`)
		case '\f':
			b.WriteString(`\f`)
		case '\n':
			b.WriteString(`\n`)
		case '\r':
			b.WriteString(`\r`)
		case '\t':
			b.WriteString(`\t`)
		default:
			if r < 0x20 {
				b.WriteString(`\u00`)
				b.WriteByte(digits[r>>4])
				b.WriteByte(digits[r&15])
			} else {
				b.WriteRune(r)
			}
		}
	}
	b.WriteByte('"')
}

// loneSurrogate reports a \u escape for half of a surrogate pair.  The Go
// decoder would replace it silently; the Python reducer refuses it.
func loneSurrogate(data []byte) bool {
	code := func(i int) int {
		if i+6 > len(data) || data[i] != '\\' || data[i+1] != 'u' {
			return -1
		}
		n, err := strconv.ParseUint(string(data[i+2:i+6]), 16, 32)
		if err != nil {
			return -1
		}
		return int(n)
	}
	for i := 0; i < len(data); i++ {
		if data[i] != '\\' {
			continue
		}
		switch c := code(i); {
		case c >= 0xd800 && c < 0xdc00:
			if low := code(i + 6); low < 0xdc00 || low > 0xdfff {
				return true
			}
			i += 11
		case c >= 0xdc00 && c <= 0xdfff:
			return true
		default:
			i++ // skip the escaped byte, so "\\ud800" stays text
		}
	}
	return false
}

// decode reads one JSON document, refusing duplicate keys, invalid UTF-8 and
// trailing data.
func decode(data []byte) (any, error) {
	if !utf8.Valid(data) || loneSurrogate(data) {
		return nil, errors.New("a shard is not valid UTF-8 text")
	}
	d := json.NewDecoder(bytes.NewReader(data))
	d.UseNumber()
	v, err := decodeValue(d, 0)
	if err != nil {
		return nil, err
	}
	if _, err := d.Token(); err != io.EOF {
		return nil, errors.New("data after the JSON document")
	}
	return v, nil
}

func decodeValue(d *json.Decoder, depth int) (any, error) {
	if depth > 32 {
		return nil, errors.New("JSON nests too deeply")
	}
	t, err := d.Token()
	if err != nil {
		return nil, err
	}
	switch t {
	case json.Delim('['):
		list := []any{}
		for d.More() {
			v, err := decodeValue(d, depth+1)
			if err != nil {
				return nil, err
			}
			list = append(list, v)
		}
		_, err := d.Token()
		return list, err
	case json.Delim('{'):
		object := map[string]any{}
		for d.More() {
			k, err := d.Token()
			if err != nil {
				return nil, err
			}
			key, ok := k.(string)
			if !ok {
				return nil, errors.New("an object key is not a string")
			}
			if _, dup := object[key]; dup {
				return nil, errors.New("duplicate JSON field " + strconv.Quote(key))
			}
			if object[key], err = decodeValue(d, depth+1); err != nil {
				return nil, err
			}
		}
		_, err := d.Token()
		return object, err
	}
	return t, nil
}

// exact requires an object with exactly these fields.
func exact(value any, fields ...string) (map[string]any, error) {
	object, ok := value.(map[string]any)
	if !ok || len(object) != len(fields) {
		return nil, errors.New("missing or unknown structured fields")
	}
	for _, f := range fields {
		if _, ok := object[f]; !ok {
			return nil, errors.New("missing or unknown structured fields")
		}
	}
	return object, nil
}

// stringList reads a bounded list of distinct one-line strings.
func stringList(value any, limit int, allowEmpty bool) ([]string, error) {
	list, ok := value.([]any)
	if !ok || len(list) > maxList || (!allowEmpty && len(list) == 0) {
		return nil, errors.New("invalid list")
	}
	seen := map[string]bool{}
	out := make([]string, 0, len(list))
	for _, x := range list {
		s, ok := x.(string)
		if !ok || s == "" || utf8.RuneCountInString(s) > limit || strings.ContainsAny(s, "\x00\n\r") || seen[s] {
			return nil, errors.New("invalid or duplicate list entry")
		}
		seen[s] = true
		out = append(out, s)
	}
	return out, nil
}

// The roles of a file record.  A null value removes the file (a tombstone),
// and only a later record that names the tombstone brings the path back.
const (
	RoleSource = "source"
	RoleTest   = "test"
	RoleConfig = "config"
	RoleDoc    = "doc"
)

var segmentName = regexp.MustCompile(`^[A-Za-z0-9_.-]+$`)

// validateFile checks a record of a file Kiln accounts for.
func validateFile(value any) error {
	o, err := exact(value, "role")
	if err != nil {
		return err
	}
	switch o["role"] {
	case RoleSource, RoleTest, RoleConfig, RoleDoc:
		return nil
	}
	return errors.New("a file is source, test, config or doc")
}

// filePath names one file relative to the package: no pattern and no way out.
func filePath(p string) error {
	if len(p) > 200 {
		return errors.New("invalid file path")
	}
	for _, part := range strings.Split(p, "/") {
		if !segmentName.MatchString(part) || part == "." || part == ".." {
			return errors.New("invalid file path")
		}
	}
	return nil
}

// pattern reports whether a path is a glob.
func pattern(p string) bool { return strings.ContainsAny(p, "*?[") }

// fetchOutput is the one pattern an action may declare: the dependency
// directory its rule's pack says a fetch fills.
func fetchOutput(path, allowed string) bool {
	before, ok := strings.CutSuffix("/"+path, "/"+allowed)
	return allowed != "" && ok && !pattern(before)
}

// relativePattern is a path or glob relative to the package; ".." may only
// lead it.
func relativePattern(p string) error {
	parts := strings.Split(p, "/")
	for len(parts) > 0 && parts[0] == ".." {
		parts = parts[1:]
	}
	if strings.Contains(p, `\`) || len(parts) == 0 {
		return errors.New("invalid action path pattern")
	}
	for _, part := range parts {
		if part == "" || part == "." || part == ".." {
			return errors.New("invalid action path pattern")
		}
	}
	return nil
}

// isSpace is Python's notion of white space, which str.strip uses.
func isSpace(r rune) bool { return unicode.IsSpace(r) || (r >= 0x1c && r <= 0x1f) }

func prose(value any) bool {
	s, ok := value.(string)
	return ok && strings.TrimFunc(s, isSpace) != "" && len(s) <= 8192
}

func validateAction(value any, fetched map[string]string) error {
	o, err := exact(value, "rule", "inputs", "uses", "outputs", "tests", "removed_tests", "why")
	if err != nil {
		return err
	}
	if rule, ok := o["rule"].(string); !ok || !plainName.MatchString(rule) {
		return errors.New("invalid action rule")
	}
	lists := []struct {
		field      string
		limit      int
		allowEmpty bool
	}{{"inputs", 256, false}, {"uses", 128, true}, {"outputs", 256, true}, {"tests", 512, true}, {"removed_tests", 512, true}}
	for _, l := range lists {
		values, err := stringList(o[l.field], l.limit, l.allowEmpty)
		if err != nil {
			return errors.New("action " + l.field + ": " + err.Error())
		}
		for _, v := range values {
			switch l.field {
			case "inputs", "outputs":
				if err := relativePattern(v); err != nil {
					return err
				}
				rule := o["rule"].(string) // checked above
				if pattern(v) && (l.field == "inputs" || !fetchOutput(v, fetched[rule])) {
					return errors.New("an action lists each file; " + v + " is a pattern")
				}
			case "uses":
				if !actionName.MatchString(v) {
					return errors.New("invalid action name in uses")
				}
			}
		}
	}
	if !prose(o["why"]) {
		return errors.New("an action must say why it exists")
	}
	return nil
}

func validateRecipe(value any) error {
	o, err := exact(value, "inputs", "outputs", "tools", "build", "test")
	if err != nil {
		return err
	}
	lists := map[string][]string{}
	for _, field := range []string{"inputs", "outputs", "tools"} {
		values, err := recipeList(o[field])
		if err != nil {
			return err
		}
		lists[field] = values
	}
	for _, p := range lists["inputs"] {
		if len(p) > 128 || !globName.MatchString(p) || strings.Contains(p, "**") || p == "." || p == ".." {
			return errors.New("unsupported input glob")
		}
	}
	for _, out := range lists["outputs"] {
		if !flatName(out) {
			return errors.New("invalid flat package path")
		}
	}
	tools := map[string]bool{}
	for _, tool := range lists["tools"] {
		if !toolName.MatchString(tool) || tool == "copy" || tool == "mkdir" || tool == "remove" || tool == "write" {
			return errors.New("invalid logical tool")
		}
		tools[tool] = true
	}
	for _, phase := range []string{"build", "test"} {
		steps, ok := o[phase].([]any)
		if !ok || len(steps) == 0 || len(steps) > 256 {
			return errors.New("invalid phase steps")
		}
		for _, step := range steps {
			argv, ok := step.([]any)
			if !ok || len(argv) == 0 {
				return errors.New("invalid literal argv")
			}
			for i, a := range argv {
				s, ok := a.(string)
				if !ok || s == "" || utf8.RuneCountInString(s) > 4096 || strings.ContainsAny(s, "\x00\n\r") || (i == 0 && !tools[s]) {
					return errors.New("invalid literal argv")
				}
			}
		}
	}
	return nil
}

// recipeList is KILN07's rule: nonempty, distinct strings.
func recipeList(value any) ([]string, error) {
	list, ok := value.([]any)
	if !ok || len(list) == 0 {
		return nil, errors.New("invalid or duplicate recipe entries")
	}
	seen := map[string]bool{}
	var out []string
	for _, x := range list {
		s, ok := x.(string)
		if !ok || seen[s] {
			return nil, errors.New("invalid or duplicate recipe entries")
		}
		seen[s] = true
		out = append(out, s)
	}
	return out, nil
}

func flatName(name string) bool { return plainName.MatchString(name) && name != "." && name != ".." }

// change is one validated entry of a shard.
type change struct {
	key      string
	previous []string
	value    any
}

func validateChange(value any, fetched map[string]string) (change, error) {
	o, err := exact(value, "key", "previous", "value")
	if err != nil {
		return change{}, err
	}
	key, ok := o["key"].(string)
	if !ok {
		return change{}, errors.New("a change has no key")
	}
	isAction := strings.HasPrefix(key, actionPrefix)
	isFile := strings.HasPrefix(key, filePrefix)
	switch {
	case isFile:
		if err := filePath(key[len(filePrefix):]); err != nil {
			return change{}, err
		}
	case isAction:
		if !actionName.MatchString(key[len(actionPrefix):]) {
			return change{}, errors.New("invalid action name")
		}
	case key != recipeKey && !flatName(key):
		return change{}, errors.New("invalid flat package path")
	}
	list, ok := o["previous"].([]any)
	if !ok || len(list) > 64 {
		return change{}, errors.New("invalid predecessor list")
	}
	c := change{key: key, value: o["value"]}
	for _, p := range list {
		s, ok := p.(string)
		if !ok || !hexName.MatchString(s) || (len(c.previous) > 0 && s <= c.previous[len(c.previous)-1]) {
			return change{}, errors.New("invalid predecessor list")
		}
		c.previous = append(c.previous, s)
	}
	switch {
	case key == recipeKey:
		err = validateRecipe(c.value)
	case isFile && c.value == nil && len(c.previous) == 0:
		err = errors.New("a tombstone must name what it removes")
	case c.value == nil:
	case isAction:
		err = validateAction(c.value, fetched)
	case isFile:
		err = validateFile(c.value)
	default:
		var f map[string]any
		if f, err = exact(c.value, "sha256", "mode"); err == nil {
			digest, isString := f["sha256"].(string)
			mode, isNumber := f["mode"].(json.Number)
			if !isString || !hexName.MatchString(digest) || !isNumber || mode.String() != "420" {
				err = errors.New("invalid file digest or mode")
			}
		}
	}
	return c, err
}

// Replay reduces a package's shards, keyed by file name within its change
// directory.  Names under "pilot/" are records, not shards, and are ignored,
// as is every other name that does not start "kiln-".  fetched maps a rule to
// the only pattern its outputs may declare; it comes from the packs, so that
// this package knows no tool.
func Replay(shards map[string][]byte, pkg string, allowForks bool, fetched map[string]string) (State, error) {
	names := make([]string, 0, len(shards))
	total := 0
	for name, data := range shards {
		if strings.HasPrefix(name, recordsPrefix) {
			continue
		}
		names = append(names, name)
		total += len(data)
	}
	if len(names) > maxShards || total > maxHistory {
		return State{}, errors.New("history limit exceeded")
	}
	sort.Strings(names)
	groups := map[string]map[string]change{}
	var digests []string
	for _, name := range names {
		data := shards[name]
		if len(data) > maxShard {
			return State{}, errors.New("shard exceeds size limit")
		}
		if !strings.HasPrefix(name, "kiln-") {
			continue
		}
		if name != "kiln-"+sum(data)+".json" {
			return State{}, errors.New("shard filename digest does not match its bytes: " + name)
		}
		if err := addShard(groups, data, pkg, fetched); err != nil {
			return State{}, errors.New(name + ": " + err.Error())
		}
		digests = append(digests, sum(data))
	}
	sort.Strings(digests)
	represented := []any{}
	for _, d := range digests {
		represented = append(represented, d)
	}
	state := State{Values: map[string]any{}, Heads: map[string][]string{}, History: sum(canonical(represented))}
	keys := make([]string, 0, len(groups))
	for k := range groups {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, key := range keys {
		tips, err := tipsOf(groups[key])
		if err != nil {
			return State{}, err
		}
		if len(tips) != 1 && !allowForks {
			return State{}, errors.New("unresolved change tips for " + key + "; use record --resolve deliberately")
		}
		state.Heads[key] = tips
		if len(tips) == 1 {
			state.Values[key] = groups[key][tips[0]].value
		}
	}
	return state, nil
}

func addShard(groups map[string]map[string]change, data []byte, pkg string, fetched map[string]string) error {
	doc, err := decode(data)
	if err != nil {
		return err
	}
	block, err := exact(doc, "schema", "package", "note", "changes")
	if err != nil {
		return err
	}
	if block["schema"] != "kiln-change/1" || block["package"] != pkg {
		return errors.New("unsupported schema or package")
	}
	if !prose(block["note"]) {
		return errors.New("invalid explanatory note")
	}
	changes, ok := block["changes"].([]any)
	if !ok || len(changes) == 0 || len(changes) > maxList {
		return errors.New("invalid changes array")
	}
	keys := map[string]bool{}
	for _, raw := range changes {
		c, err := validateChange(raw, fetched)
		if err != nil {
			return err
		}
		if keys[c.key] {
			return errors.New("duplicate entity in a shard")
		}
		keys[c.key] = true
		if groups[c.key] == nil {
			groups[c.key] = map[string]change{}
		}
		groups[c.key][sum(canonical(raw))] = c
	}
	return nil
}

// tipsOf checks that the predecessor graph is complete and acyclic and returns
// the changes nothing replaces.
func tipsOf(nodes map[string]change) ([]string, error) {
	consumed := map[string]bool{}
	children := map[string][]string{}
	pending := map[string]int{}
	var ready []string
	for id, c := range nodes {
		pending[id] = len(c.previous)
		if len(c.previous) == 0 {
			ready = append(ready, id)
		}
		for _, parent := range c.previous {
			if _, ok := nodes[parent]; !ok {
				return nil, errors.New("missing or wrong-key predecessor")
			}
			consumed[parent] = true
			children[parent] = append(children[parent], id)
		}
	}
	visited := 0
	for len(ready) > 0 {
		id := ready[len(ready)-1]
		ready = ready[:len(ready)-1]
		visited++
		for _, child := range children[id] {
			if pending[child]--; pending[child] == 0 {
				ready = append(ready, child)
			}
		}
	}
	if visited != len(nodes) {
		return nil, errors.New("cyclic predecessor graph")
	}
	tips := []string{}
	for id := range nodes {
		if !consumed[id] {
			tips = append(tips, id)
		}
	}
	sort.Strings(tips)
	return tips, nil
}
