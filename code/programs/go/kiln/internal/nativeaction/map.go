// Package nativeaction maps bounded nativecapture values to KILN02 action keys.
// It performs no host operations and makes no execution or cache decision.
package nativeaction

import (
	"errors"
	"math"
	"strconv"
	"unicode/utf8"

	ak "github.com/adhithyan15/coding-adventures/code/packages/go/action-key"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativecapture"
)

const (
	maxRecipeBytes = 256 << 10
	maxPreimage    = 1 << 20
)

type writer struct {
	b   []byte
	n   uint64
	err error
}

// The same closed writer counts first and emits second. In count mode b is
// nil, so no complete recipe is retained. The numeric count describes encoded
// bytes, not Go allocator capacity or total process memory.

func (w *writer) put(p []byte) {
	if w.err != nil {
		return
	}
	if uint64(len(p)) > math.MaxUint64-w.n {
		w.err = errors.New(msgEncodedLengthOverflow)
		return
	}
	w.n += uint64(len(p))
	if w.b != nil {
		w.b = append(w.b, p...)
	}
}
func (w *writer) raw(s string) { w.put([]byte(s)) }
func (w *writer) quoted(s string) {
	if !utf8.ValidString(s) {
		w.err = errors.New(msgInvalidUTF8)
		return
	}
	w.raw(`"`)
	for _, r := range s {
		switch r {
		case '"', '\\':
			w.raw(`\`)
			w.put([]byte{byte(r)})
		case '\b':
			w.raw(`\b`)
		case '\f':
			w.raw(`\f`)
		case '\n':
			w.raw(`\n`)
		case '\r':
			w.raw(`\r`)
		case '\t':
			w.raw(`\t`)
		case 0x2028:
			w.raw(`\u2028`)
		case 0x2029:
			w.raw(`\u2029`)
		default:
			if r < 0x20 {
				const hex = "0123456789abcdef"
				w.raw(`\u00`)
				w.put([]byte{hex[byte(r)>>4], hex[byte(r)&15]})
			} else {
				var buf [utf8.UTFMax]byte
				n := utf8.EncodeRune(buf[:], r)
				w.put(buf[:n])
			}
		}
	}
	w.raw(`"`)
}
func (w *writer) integer(n int64) {
	if n < 0 {
		w.err = errors.New(msgNegativeInteger)
		return
	}
	w.raw(strconv.FormatInt(n, 10))
}
func (w *writer) identity(i nativecapture.Identity) {
	w.raw(`{"size":`)
	w.integer(i.Size)
	w.raw(`,"sha256":`)
	w.quoted(i.SHA256)
	w.raw(`}`)
}

func (w *writer) sourceInput(x nativecapture.SourceInput, f nativecapture.SourceFile) {
	w.raw(`{"path":`)
	w.quoted(x.Path)
	w.raw(`,"size":`)
	w.integer(f.Size)
	w.raw(`,"sha256":`)
	w.quoted(f.SHA256)
	w.raw(`,"mode":`)
	w.integer(int64(x.Mode))
	w.raw(`}`)
}
func (w *writer) product(x nativecapture.ProductInput) {
	w.raw(`{"path":`)
	w.quoted(x.Path)
	w.raw(`,"size":`)
	w.integer(x.Size)
	w.raw(`,"sha256":`)
	w.quoted(x.SHA256)
	w.raw(`,"mode":`)
	w.integer(int64(x.Mode))
	w.raw(`}`)
}

func findSource(files []nativecapture.SourceFile, path string) (nativecapture.SourceFile, bool) {
	for _, f := range files {
		if f.Path == path {
			return f, true
		}
	}
	return nativecapture.SourceFile{}, false
}

// All values below are borrowed from Complete's owned snapshot. A source mode
// belongs to a phase, while its content identity belongs to the shared source
// table. Product identities describe original bytes and their modes describe
// the initial test copy. Keeping both roles prevents Exec's one bit from
// erasing the full mode recorded in the recipe.
func recipe(w *writer, s nativecapture.Snapshot, phase string, p nativecapture.Phase) {
	w.raw(`{"schema":1,"profile":`)
	w.quoted(s.Profile)
	w.raw(`,"platform":{"os":`)
	w.quoted(s.Platform.OS)
	w.raw(`,"arch":`)
	w.quoted(s.Platform.Arch)
	w.raw(`},"package":`)
	w.quoted(s.Package)
	w.raw(`,"target":`)
	w.quoted(s.Target)
	w.raw(`,"expanded_plan":`)
	w.identity(s.ExpandedPlan)
	w.raw(`,"frozen_build":`)
	w.identity(s.FrozenBuild)
	w.raw(`,"runner":{"size":`)
	w.integer(s.Runner.Size)
	w.raw(`,"sha256":`)
	w.quoted(s.Runner.SHA256)
	w.raw(`,"mode":`)
	w.integer(int64(s.Runner.Mode))
	w.raw(`},"phase":`)
	w.quoted(phase)
	w.raw(`,"source_inputs":[`)
	for i, x := range p.SourceInputs {
		if i != 0 {
			w.raw(`,`)
		}
		f, ok := findSource(s.SourceFiles, x.Path)
		if !ok {
			w.err = errors.New(msgUnjoinedSourceInput)
			return
		}
		w.sourceInput(x, f)
	}
	w.raw(`],"products":[`)
	for i, x := range p.ProductInputs {
		if i != 0 {
			w.raw(`,`)
		}
		w.product(x)
	}
	w.raw(`],"steps":[`)
	for i, x := range p.Steps {
		if i != 0 {
			w.raw(`,`)
		}
		w.raw(`{"index":`)
		w.integer(int64(x.Index))
		w.raw(`,"kind":`)
		w.quoted(x.Kind)
		w.raw(`,"name":`)
		w.quoted(x.Name)
		w.raw(`,"argv":`)
		w.identity(x.Argv)
		w.raw(`,"cwd":`)
		w.identity(x.Cwd)
		w.raw(`}`)
	}
	w.raw(`]}`)
}

func lowerID(s string) bool {
	if len(s) != 64 {
		return false
	}
	for _, c := range s {
		if !(c >= '0' && c <= '9' || c >= 'a' && c <= 'f') {
			return false
		}
	}
	return true
}
func validID(i nativecapture.Identity, max int64, nonempty bool) bool {
	return i.Size >= 0 && i.Size <= max && (!nonempty || i.Size > 0) && lowerID(i.SHA256)
}
func add(total *uint64, n uint64) bool {
	if n > math.MaxUint64-*total {
		return false
	}
	*total += n
	return true
}

// These private layers borrow the one owned completion. Counting is separate
// from key emission so the request encoder can preflight BOTH phases first.
func validateCompleted(s nativecapture.Snapshot, snapshot []byte) error {
	if s.Schema != nativecapture.SnapshotSchema || s.Profile != nativecapture.Profile ||
		s.Platform.OS != "linux" || s.Platform.Arch != "amd64" ||
		len(s.Tools) != 0 || len(s.Phases) != 2 || len(snapshot) == 0 {
		return errors.New(msgSnapshotEligibility)
	}
	if !validID(s.FrozenBuild, 1<<20, false) ||
		!validID(s.ExpandedPlan, 16<<20, false) ||
		!validID(s.Runner.Identity, 64<<20, true) ||
		s.Runner.Mode != 320 {
		return errors.New(msgSnapshotIdentity)
	}
	for i, p := range s.Phases {
		want := "build"
		if i == 1 {
			want = "test"
		}
		if p.Name != want || len(p.SourceInputs) > 4096 || len(p.ProductInputs) > 256 || len(p.Steps) > 256 {
			return errors.New(msgPhaseStructure)
		}
		if i == 0 && len(p.ProductInputs) != 0 {
			return errors.New(msgBuildProducts)
		}
		for _, st := range p.Steps {
			if st.Kind != "builtin" || st.Action != "" || st.Configuration != nil ||
				!validID(st.Argv, 16<<20, false) || !validID(st.Cwd, 4096, false) {
				return errors.New(msgStepEligibility)
			}
		}
	}
	return nil
}

func validateMappedPhase(s nativecapture.Snapshot, p nativecapture.Phase) error {
	for _, x := range p.SourceInputs {
		if x.Mode < 0 || x.Mode > 4095 {
			return errors.New(msgSourceInputMode)
		}
		f, ok := findSource(s.SourceFiles, x.Path)
		if !ok || !validID(f.Identity, 16<<20, false) {
			return errors.New(msgSourceInputJoin)
		}
	}
	for _, x := range p.ProductInputs {
		if x.Mode < 0 || x.Mode > 4095 || !validID(x.Identity, 16<<20, false) {
			return errors.New(msgProductInput)
		}
	}

	return nil
}

func measureMappedPhase(s nativecapture.Snapshot, phase string, p nativecapture.Phase) (uint64, error) {
	// No complete recipe or action digest copy exists until BOTH encoded
	// budgets pass. The fixed framing overhead is derived from KILN02; each
	// file row adds a length-framed path, two tags and a framed 32-byte digest.
	counter := &writer{}
	recipe(counter, s, phase, p)
	counter.raw("\n")
	if counter.err != nil || counter.n > maxRecipeBytes {
		return 0, errors.New(msgRecipeSize)
	}
	rlen := counter.n

	total := uint64(244)
	if !add(&total, uint64(len(s.Target))) ||
		!add(&total, uint64(len(phase))) ||
		!add(&total, rlen) {
		return 0, errors.New(msgPreimageSizeOverflow)
	}
	for _, x := range p.SourceInputs {
		if !add(&total, 50) || !add(&total, uint64(len(x.Path))) {
			return 0, errors.New(msgPreimageSizeOverflow)
		}
	}
	for _, x := range p.ProductInputs {
		if !add(&total, 50) || !add(&total, uint64(len(x.Path))) {
			return 0, errors.New(msgPreimageSizeOverflow)
		}
	}
	if total > maxPreimage || rlen > maxPreimage-total {
		return 0, errors.New(msgPreimageSize)
	}

	return rlen, nil
}

func keyFromCompletedPhase(s nativecapture.Snapshot, phase string, p nativecapture.Phase, rlen uint64) ([32]byte, error) {
	var zero [32]byte
	// The emission pass uses the very same field order and escaping routine.
	// Snapshot values cannot change during this synchronous call; concurrent
	// mutation of products is forbidden by the caller ownership contract.
	emitter := &writer{b: make([]byte, 0, int(rlen))}
	recipe(emitter, s, phase, p)
	emitter.raw("\n")
	if emitter.err != nil || emitter.n != rlen {
		return zero, errors.New(msgRecipeEncoding)
	}

	inputs := make([]ak.FileEntry, 0, len(p.SourceInputs))
	for _, x := range p.SourceInputs {
		f, _ := findSource(s.SourceFiles, x.Path)
		digest := make([]byte, 32)
		for i := range digest {
			var v byte
			for j := 0; j < 2; j++ {
				c := f.SHA256[i*2+j]
				v <<= 4
				if c >= '0' && c <= '9' {
					v |= c - '0'
				} else {
					v |= c - 'a' + 10
				}
			}
			digest[i] = v
		}
		exec := uint8(0)
		if x.Mode&0111 != 0 {
			exec = 1
		}
		inputs = append(inputs, ak.FileEntry{Path: x.Path, Kind: ak.KindFile, Exec: exec, Digest: digest})
	}
	reads := make([]ak.FileEntry, 0, len(p.ProductInputs))
	for _, x := range p.ProductInputs {
		digest := make([]byte, 32)
		for i := range digest {
			var v byte
			for j := 0; j < 2; j++ {
				c := x.SHA256[i*2+j]
				v <<= 4
				if c >= '0' && c <= '9' {
					v |= c - '0'
				} else {
					v |= c - 'a' + 10
				}
			}
			digest[i] = v
		}
		exec := uint8(0)
		if x.Mode&0111 != 0 {
			exec = 1
		}
		reads = append(reads, ak.FileEntry{Path: x.Path, Kind: ak.KindFile, Exec: exec, Digest: digest})
	}

	return ak.Key(ak.Action{
		SemanticsVersion: 3,
		OS:               "linux",
		Arch:             "x64",
		Target:           s.Target,
		Phase:            phase,
		Recipe:           emitter.b,
		Inputs:           inputs,
		Reads:            reads,
		Consumed:         []ak.Consumed{},
		Tools:            []ak.Tool{},
		Env:              []ak.EnvVar{},
	})
}

// MapNativeAction returns one audit key and retains no caller-owned objects.
// Prepare established the plan/handoff joins; Complete validates the original
// product association once. Neither operation proves that supplied facts are
// true. This mapper must never be used as cache or execution-skip authority.
func MapNativeAction(prepared *nativecapture.Prepared, products []nativecapture.ProductInput, phase string) ([32]byte, error) {
	var zero [32]byte
	if phase != "build" && phase != "test" {
		return zero, errors.New(msgInvalidPhase)
	}
	if prepared == nil {
		return zero, errors.New(msgNilPrepared)
	}
	s, snapshot, _, err := prepared.Complete(products)
	if err != nil {
		return zero, err
	}
	if err := validateCompleted(s, snapshot); err != nil {
		return zero, err
	}
	selected := s.Phases[0]
	if phase == "test" {
		selected = s.Phases[1]
	}
	if err := validateMappedPhase(s, selected); err != nil {
		return zero, err
	}
	rlen, err := measureMappedPhase(s, phase, selected)
	if err != nil {
		return zero, err
	}
	return keyFromCompletedPhase(s, phase, selected, rlen)
}
