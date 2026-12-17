// Package siteinputs validates the two closed Stage A site declarations.
// It is deliberately data-only: roots select rows and grant no filesystem authority.
package siteinputs

import (
	"crypto/sha256"
	"encoding/binary"
)

const declarationMaxBytes = 4096

type rootKind uint8

const (
	rootInvalid rootKind = iota
	rootBlog
	rootLandingPage
)

// ExpectedSiteRoot is an opaque selector for one row of the closed declaration table.
type ExpectedSiteRoot struct{ kind rootKind }

func BlogSiteRoot() ExpectedSiteRoot        { return ExpectedSiteRoot{kind: rootBlog} }
func LandingPageSiteRoot() ExpectedSiteRoot { return ExpectedSiteRoot{kind: rootLandingPage} }

// Declaration is a validated immutable value. Its representation is private so
// callers cannot manufacture a partially validated declaration.
type Declaration struct {
	version          uint8
	graphKey         string
	packageRoot      string
	sourceProfile    string
	authoredTrees    [1]string
	authoredTreesLen uint8
	authoredFiles    [1]string
	authoredFilesLen uint8
	digest           [32]byte
}

func (d Declaration) Version() uint8        { return d.version }
func (d Declaration) GraphKey() string      { return d.graphKey }
func (d Declaration) PackageRoot() string   { return d.packageRoot }
func (d Declaration) SourceProfile() string { return d.sourceProfile }
func (d Declaration) Digest() [32]byte      { return d.digest }
func (d Declaration) AuthoredTrees() []string {
	out := make([]string, int(d.authoredTreesLen))
	copy(out, d.authoredTrees[:d.authoredTreesLen])
	return out
}
func (d Declaration) AuthoredFiles() []string {
	out := make([]string, int(d.authoredFilesLen))
	copy(out, d.authoredFiles[:d.authoredFilesLen])
	return out
}

// SiteInputError contains only a stable contract code; it never retains input bytes.
type SiteInputError struct{ code string }

func (e *SiteInputError) Error() string {
	if e == nil {
		return "site input error"
	}
	return e.code
}
func (e *SiteInputError) Code() string {
	if e == nil {
		return ""
	}
	return e.code
}

// InvalidExpectedSiteRootError identifies programmer misuse outside the hostile-input domain.
type InvalidExpectedSiteRootError struct{}

func (*InvalidExpectedSiteRootError) Error() string { return "invalid expected site root" }

func inputError(code string) error               { return &SiteInputError{code: code} }
func zeroOnError(err error) (Declaration, error) { return Declaration{}, err }

// parsedDeclaration is the scanner's bounded semantic output. json.go supplies
// parseDeclarationJSON, which validates the entire exact object span before returning it.
type parsedDeclaration struct {
	versionToken        string
	graphKey            string
	packageRoot         string
	sourceProfile       string
	authoredTrees       []string
	authoredFiles       []string
	unknown             bool
	multipleArrayValues bool
}

// ParseSiteInputsDeclaration validates one exact brace-to-brace declaration span.
func ParseSiteInputsDeclaration(raw []byte, expectedRoot ExpectedSiteRoot) (Declaration, error) {
	if expectedRoot.kind != rootBlog && expectedRoot.kind != rootLandingPage {
		return zeroOnError(&InvalidExpectedSiteRootError{})
	}
	if len(raw) > declarationMaxBytes {
		return zeroOnError(inputError("SITE_INPUT_BYTES_TOO_LARGE"))
	}
	p, err := parseDeclarationJSON(raw)
	if err != nil {
		return zeroOnError(err)
	}
	if p.versionToken != "1" {
		if isUnsupportedInteger(p.versionToken) {
			return zeroOnError(inputError("SITE_INPUT_DECLARATION_VERSION_UNSUPPORTED"))
		}
		return zeroOnError(inputError("SITE_INPUT_DECLARATION_MALFORMED"))
	}
	if p.unknown {
		return zeroOnError(inputError("SITE_INPUT_DECLARATION_UNKNOWN_MEMBER"))
	}
	if p.multipleArrayValues {
		return zeroOnError(inputError("SITE_INPUT_DECLARATION_BINDING_MISMATCH"))
	}
	row := declarationRow(expectedRoot.kind)
	if p.graphKey != row.graphKey || p.packageRoot != row.packageRoot || p.sourceProfile != row.sourceProfile || !equalStrings(p.authoredTrees, row.authoredTrees) || !equalStrings(p.authoredFiles, row.authoredFiles) {
		return zeroOnError(inputError("SITE_INPUT_DECLARATION_BINDING_MISMATCH"))
	}
	d := Declaration{version: 1, graphKey: row.graphKey, packageRoot: row.packageRoot, sourceProfile: row.sourceProfile, authoredTreesLen: uint8(len(row.authoredTrees)), authoredFilesLen: uint8(len(row.authoredFiles))}
	copy(d.authoredTrees[:], row.authoredTrees)
	copy(d.authoredFiles[:], row.authoredFiles)
	frame := frameForDeclaration(d)
	d.digest = sha256.Sum256(frame)
	return d, nil
}

type declarationTableRow struct {
	graphKey, packageRoot, sourceProfile string
	authoredTrees, authoredFiles         []string
}

func declarationRow(k rootKind) declarationTableRow {
	if k == rootBlog {
		return declarationTableRow{"unknown/blog", "code/sites/blog", "typescript", []string{"data"}, []string{}}
	}
	return declarationTableRow{"unknown/landing-page", "code/sites/landing-page", "typescript", []string{"data"}, []string{"landing.css"}}
}
func equalStrings(a, b []string) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if a[i] != b[i] {
			return false
		}
	}
	return true
}
func isUnsupportedInteger(s string) bool {
	if len(s) == 0 || len(s) > 9 || (len(s) > 1 && s[0] == '0') {
		return false
	}
	for _, c := range s {
		if c < '0' || c > '9' {
			return false
		}
	}
	return s != "1"
}

const frameMagic = "coding-adventures/site-inputs/declaration/v1\x00"

func appendU64(dst []byte, n uint64) []byte {
	var b [8]byte
	binary.BigEndian.PutUint64(b[:], n)
	return append(dst, b[:]...)
}
func appendString(dst []byte, s string) []byte {
	dst = appendU64(dst, uint64(len(s)))
	return append(dst, []byte(s)...)
}
func appendList(dst []byte, x []string) []byte {
	dst = appendU64(dst, uint64(len(x)))
	for _, s := range x {
		dst = appendString(dst, s)
	}
	return dst
}
func frameForDeclaration(d Declaration) []byte {
	out := append([]byte(nil), frameMagic...)
	out = appendU64(out, uint64(d.version))
	out = appendString(out, d.graphKey)
	out = appendString(out, d.packageRoot)
	out = appendString(out, d.sourceProfile)
	out = appendList(out, d.AuthoredTrees())
	out = appendList(out, d.AuthoredFiles())
	return out
}
