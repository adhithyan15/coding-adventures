package npm

// The compiler's source map, decoded (KILN22 section 4.5).
//
// The compiler writes "<name>.js.map" beside "<name>.js".  Its "mappings" is
// one string: lines of the .js separated by ";", segments by ",", and each
// segment a few numbers in base 64 with a continuation bit (VLQ):
//
//	[generated column, source index, source line, source column, (name)]
//
// Every number is a difference from the one before; the generated column
// starts again on each line.  Columns count UTF-16 code units, as the
// coverage offsets do.
//
// Only the compiler may write a map: the configuration must ask for one, and
// no source or test may name one (sources.go).  The checks here are on top of
// that, and refuse any shape the compiler does not write for one source file.

import (
	"errors"
	"path"
	"strconv"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// The bounds of section 4.5.
const (
	maxBuiltBytes = 4 << 20
	maxSegments   = 500_000
)

// segment maps generated column col to a source position, or to nothing.
type segment struct {
	col, line, srcCol int
	mapped            bool
}

// readMap reads the map at name, which must be of exactly one source, the
// file want.  The result has one list of segments per generated line.
func readMap(read kp.Reader, name, want string) ([][]segment, error) {
	o, err := readObject(read, name)
	if err != nil {
		return nil, err
	}
	bad := func(what string) ([][]segment, error) { return nil, errors.New(name + " " + what) }
	if v, ok := o["version"].(interface{ String() string }); !ok || v.String() != "3" {
		return bad("is not a version 3 source map")
	}
	if _, has := o["sections"]; has {
		return bad("has sections")
	}
	root := ""
	if v, has := o["sourceRoot"]; has {
		s, ok := v.(string)
		if !ok {
			return bad("has a sourceRoot that is not a string")
		}
		root = s
	}
	sources, err := stringList(o, "sources")
	if err != nil || len(sources) != 1 {
		return bad("does not name exactly one source")
	}
	if path.IsAbs(root) || path.IsAbs(sources[0]) || path.Join(path.Dir(name), root, sources[0]) != want {
		return bad("is not a map of " + want)
	}
	mappings, ok := o["mappings"].(string)
	if !ok {
		return bad("has no mappings")
	}
	lines, err := decodeMappings(mappings)
	if err != nil {
		return bad(err.Error())
	}
	return lines, nil
}

const base64Digits = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"

// vlq reads one number from the front of s.  The low bit is the sign.
func vlq(s string) (int, string, error) {
	n, shift := 0, 0
	for i := 0; i < len(s); i++ {
		d := strings.IndexByte(base64Digits, s[i])
		if d < 0 || shift > 30 {
			break
		}
		n |= (d & 31) << shift
		if d&32 == 0 {
			if n&1 != 0 {
				return -(n >> 1), s[i+1:], nil
			}
			return n >> 1, s[i+1:], nil
		}
		shift += 5
	}
	return 0, "", errors.New("has a malformed number in its mappings")
}

// decodeMappings turns the whole string into absolute positions.
func decodeMappings(mappings string) ([][]segment, error) {
	if count := strings.Count(mappings, ",") + strings.Count(mappings, ";"); count >= maxSegments {
		return nil, errors.New("has more than " + strconv.Itoa(maxSegments) + " segments")
	}
	var lines [][]segment
	source, line, srcCol := 0, 0, 0
	for _, text := range strings.Split(mappings, ";") {
		var out []segment
		col := 0
		for _, one := range strings.Split(text, ",") {
			if one == "" {
				continue
			}
			var field [5]int
			n := 0
			for ; one != "" && n < len(field); n++ {
				v, rest, err := vlq(one)
				if err != nil {
					return nil, err
				}
				field[n], one = v, rest
			}
			if one != "" || (n != 1 && n != 4 && n != 5) {
				return nil, errors.New("has a segment of the wrong size")
			}
			col += field[0]
			s := segment{col: col}
			if n > 1 {
				source, line, srcCol = source+field[1], line+field[2], srcCol+field[3]
				s.line, s.srcCol, s.mapped = line, srcCol, true
			}
			if col < 0 || (n > 1 && (source != 0 || line < 0 || srcCol < 0)) {
				return nil, errors.New("has a position outside its files")
			}
			out = append(out, s)
		}
		lines = append(lines, out)
	}
	return lines, nil
}
