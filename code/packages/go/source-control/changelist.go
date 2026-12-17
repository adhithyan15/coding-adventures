package sourcecontrol

import (
	"bytes"
	"context"
	"strings"
)

// # The change list: a neutral way to hand an answer over
//
// Sometimes the answer to "what changed?" comes from outside this process:
// a CI system computed it, or a storage system with no adapter yet can
// export it. The change list is the one format for that. It names no
// storage system and carries nothing but the answer:
//
//	kiln.change-list/1
//	from <revision>
//	to <revision>
//	added code/new.go
//	deleted code/old.go
//	modified docs/a b.md
//
// or, when the producer could not tell:
//
//	kiln.change-list/1
//	from <revision>
//	to <revision>
//	everything
//
// The rules are strict on purpose, so that there is exactly one way to
// write each answer and no accidental leniency for producers to rely on:
//
//   - every line, including the last, ends with a single LF; no CR, no
//     blank lines, nothing after the last line;
//   - the header is exactly the three lines above, in that order;
//   - a change line is a kind word, one space, and a path (which may itself
//     contain spaces); the path follows ValidatePath;
//   - changes are listed in strictly increasing bytewise path order, so a
//     path appears at most once;
//   - "everything" stands alone.
//
// The from and to lines bind the list to one query. A list presented for a
// different query is refused, so a stale list cannot be reused by mistake.
//
// EncodeChangeList writes this form; DecodeChangeList accepts only it.
// Decoding and then encoding gives back the same bytes.

// EncodeChangeList writes the canonical change list for set as the answer
// to q.
func EncodeChangeList(q Query, set ChangeSet) ([]byte, error) {
	if !q.Valid() {
		return nil, fail(ProblemIncompleteQuery, -1)
	}
	var b bytes.Buffer
	b.WriteString(ChangeListFormat + listNewline)
	b.WriteString(listFromPrefix + q.From.text + listNewline)
	b.WriteString(listToPrefix + q.To.text + listNewline)
	if set.everything {
		b.WriteString(listEverything + listNewline)
		return b.Bytes(), nil
	}
	for _, ch := range set.changes {
		b.WriteString(ch.Kind.String() + listSeparator + ch.Path + listNewline)
	}
	return b.Bytes(), nil
}

// DecodeChangeList reads a change list and returns the query it answers and
// the answer. It refuses anything not in the canonical form described above,
// with an *Error whose Index is the 1-based line number (or -1).
func DecodeChangeList(data []byte, limits Limits) (Query, ChangeSet, error) {
	if !limits.Valid() {
		return Query{}, ChangeSet{}, fail(ProblemInvalidLimits, -1)
	}
	if len(data) > limits.MaxInput {
		return Query{}, ChangeSet{}, fail(ProblemInputTooLarge, -1)
	}
	if len(data) == 0 || data[len(data)-1] != listNewline[0] {
		return Query{}, ChangeSet{}, fail(ProblemMissingFinalNewline, -1)
	}
	// Lines are read one at a time and only kept paths are copied, so memory
	// stays proportional to MaxChanges however hostile the input is.
	r := lineReader{data: data}
	format, _ := r.next()
	fromLine, ok1 := r.next()
	toLine, ok2 := r.next()
	if !ok1 || !ok2 {
		return Query{}, ChangeSet{}, fail(ProblemIncompleteHeader, -1)
	}
	if string(format) != ChangeListFormat {
		return Query{}, ChangeSet{}, fail(ProblemWrongFormat, 1)
	}
	from, ok := headerRevision(string(fromLine), listFromPrefix)
	if !ok {
		return Query{}, ChangeSet{}, fail(ProblemBadFromLine, 2)
	}
	to, ok := headerRevision(string(toLine), listToPrefix)
	if !ok {
		return Query{}, ChangeSet{}, fail(ProblemBadToLine, 3)
	}
	q := Query{From: from, To: to}
	var changes []Change
	for !r.done() {
		n := r.number + 1
		line, _ := r.next()
		if n == 4 && r.done() && string(line) == listEverything {
			return q, EverythingChanged(), nil
		}
		if len(changes) >= limits.MaxChanges {
			return Query{}, ChangeSet{}, fail(ProblemTooManyChanges, -1)
		}
		word, path, ok := strings.Cut(string(line), listSeparator)
		if !ok {
			return Query{}, ChangeSet{}, fail(ProblemNotAChange, n)
		}
		kind, ok := wordKind(word)
		if !ok {
			return Query{}, ChangeSet{}, fail(ProblemUnknownKind, n)
		}
		if p := ValidatePath(path, limits.MaxPathBytes); p != ProblemNone {
			return Query{}, ChangeSet{}, fail(p, n)
		}
		if len(changes) > 0 && path <= changes[len(changes)-1].Path {
			return Query{}, ChangeSet{}, fail(ProblemOutOfOrder, n)
		}
		changes = append(changes, Change{Path: path, Kind: kind})
	}
	// Already validated, sorted and unique, so this cannot fail; it keeps
	// one constructor for every ChangeSet.
	set, err := NewChangeSet(changes, limits)
	return q, set, err
}

// lineReader walks LF-terminated lines without copying them. The input is
// known to end with a LF, so every line has one.
type lineReader struct {
	data   []byte
	pos    int
	number int // lines read so far
}

func (r *lineReader) done() bool { return r.pos >= len(r.data) }

func (r *lineReader) next() ([]byte, bool) {
	if r.done() {
		return nil, false
	}
	start := r.pos
	for r.data[r.pos] != listNewline[0] {
		r.pos++
	}
	line := r.data[start:r.pos]
	r.pos++
	r.number++
	return line, true
}

func headerRevision(line, prefix string) (Revision, bool) {
	text, ok := strings.CutPrefix(line, prefix)
	if !ok {
		return Revision{}, false
	}
	rev, err := NewRevision(text)
	return rev, err == nil
}

// ChangeList is a ChangeProvider that answers from a change list someone
// handed over. It answers only the query the list names.
type ChangeList struct {
	Data   []byte
	Limits Limits
}

// Changes decodes the list and returns its answer if it answers q.
func (c ChangeList) Changes(ctx context.Context, q Query) (ChangeSet, error) {
	if err := ctx.Err(); err != nil {
		return ChangeSet{}, err
	}
	listQ, set, err := DecodeChangeList(c.Data, c.Limits)
	if err != nil {
		return ChangeSet{}, err
	}
	if listQ != q {
		return ChangeSet{}, fail(ProblemQueryMismatch, -1)
	}
	return set, nil
}
