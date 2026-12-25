package main

// Which Warrant document a crate's evidence row watches
// =====================================================
//
// A Rust crate that runs `gen_evidence --check` names its Warrant document on
// the `spec` line of its evidence.bindings. The document is one of two shapes,
// the same two `EvidenceBindingFile::validate_paths` accepts (warrant-grammar,
// binding.rs):
//
//	code/specs/<crate>.warrant                     the crate's own document
//	code/specs/contracts/<crate>/<crate>.warrant   the crate's own contract
//
// The rows in repositoryInputConsumers are a static table, so they cannot know
// which of the two a crate chose. bindWarrantEvidenceRows reads the `spec` line
// and narrows each row to exactly that file. This file does no I/O of its own:
// the caller passes a repositoryReader, and only the program's wiring decides
// that it reads the checkout.
//
//	evidence.bindings says                  the row watches
//	--------------------------------------  ----------------------------------
//	spec code/specs/lzw.warrant             that file only
//	spec code/specs/contracts/lzw/lzw...    that file only
//	spec code/specs/other.warrant           nothing: selection fails (closed)
//	(no evidence.bindings)                  both shapes (the unbound row)

import (
	"errors"
	"io/fs"
	"strconv"
	"strings"
)

// repositoryReader returns the bytes of one repository-relative, slash-separated
// file. A missing file is reported with an error matching fs.ErrNotExist.
type repositoryReader func(path string) ([]byte, error)

// warrantSpecCandidates lists the two legal documents of a crate.
func warrantSpecCandidates(crate string) []string {
	return []string{
		"code/specs/" + crate + ".warrant",
		"code/specs/contracts/" + crate + "/" + crate + ".warrant",
	}
}

// warrantSpecFromBindings returns the document named by a bindings file.
//
// Lines are trimmed; blank lines and `#` comments are skipped; the key is the
// first whitespace-separated word, as in the Rust parser. There must be exactly
// one `spec` line, and its value must equal one of the two candidates byte for
// byte. Exact equality is the whole check: traversal, absolute paths,
// backslashes and a mismatched <c>/<c> name are all simply unequal.
func warrantSpecFromBindings(crate string, bindings []byte) (string, error) {
	var specs []string
	for _, line := range strings.Split(string(bindings), "\n") {
		words := strings.Fields(line)
		if len(words) > 0 && words[0] == "spec" {
			specs = append(specs, strings.TrimSpace(strings.TrimPrefix(strings.TrimSpace(line), "spec")))
		}
	}
	if len(specs) != 1 {
		return "", errors.New("want exactly one `spec` line, found " + strconv.Itoa(len(specs)))
	}
	candidates := warrantSpecCandidates(crate)
	for _, candidate := range candidates {
		if specs[0] == candidate {
			return candidate, nil
		}
	}
	return "", errors.New("spec " + strconv.Quote(specs[0]) + " must be " +
		strconv.Quote(candidates[0]) + " or " + strconv.Quote(candidates[1]))
}

// bindWarrantEvidenceRows returns a copy of consumers in which every
// warrantEvidenceRow watches the document its crate's evidence.bindings names.
// An unreadable or ill-shaped bindings file is an error: guessing would leave
// the real document unwatched.
func bindWarrantEvidenceRows(consumers []repositoryInputConsumer, read repositoryReader) ([]repositoryInputConsumer, error) {
	bound := append([]repositoryInputConsumer(nil), consumers...)
	for i, row := range bound {
		if row.language != "rust" || !strings.HasPrefix(row.inputs, warrantEvidenceInputsPrefix) {
			continue
		}
		crate := strings.TrimPrefix(row.name, "rust/")
		path := "code/packages/rust/" + crate + "/evidence.bindings"
		data, err := read(path)
		if errors.Is(err, fs.ErrNotExist) {
			continue // nothing names a document, so the row keeps both
		}
		if err != nil {
			return nil, errors.Join(errors.New("read "+path), err)
		}
		spec, err := warrantSpecFromBindings(crate, data)
		if err != nil {
			return nil, errors.New(path + ": " + err.Error())
		}
		bound[i] = warrantEvidenceRowFor(crate, spec)
	}
	return bound, nil
}
