// Package key preserves Kiln's internal imports while the standalone actionkey
// package owns every protocol encoder and digest. Vector JSON conformance and
// native vector-file loading remain at this Kiln application boundary.
package key

import actionkey "github.com/adhithyan15/coding-adventures/code/packages/go/action-key"

const SchemaVersion = actionkey.SchemaVersion
const PhaseFetch = actionkey.PhaseFetch
const PhaseBuild = actionkey.PhaseBuild
const PhaseTest = actionkey.PhaseTest
const KindFile = actionkey.KindFile
const KindLink = actionkey.KindLink
const ToolAbsent = actionkey.ToolAbsent
const ToolManaged = actionkey.ToolManaged
const ToolHost = actionkey.ToolHost
const ToolInRepo = actionkey.ToolInRepo
const DigestLength = actionkey.DigestLength
const OriginEnv = actionkey.OriginEnv
const OriginPass = actionkey.OriginPass

type FileEntry = actionkey.FileEntry
type Consumed = actionkey.Consumed
type Tool = actionkey.Tool
type EnvVar = actionkey.EnvVar
type Action = actionkey.Action
type NamedFile = actionkey.NamedFile

// ValidatePath delegates to the single standalone protocol implementation.
func ValidatePath(p string) error { return actionkey.ValidatePath(p) }

// Validate delegates to the single standalone protocol implementation.
func Validate(a Action) error { return actionkey.Validate(a) }

// Preimage delegates to the single standalone protocol implementation.
func Preimage(a Action) ([]byte, error) { return actionkey.Preimage(a) }

// ToolsDigest delegates to the single standalone protocol implementation.
func ToolsDigest(es []Tool) ([32]byte, error) { return actionkey.ToolsDigest(es) }

// EnvDigest delegates to the single standalone protocol implementation.
func EnvDigest(es []EnvVar) ([32]byte, error) { return actionkey.EnvDigest(es) }

// FilesDigest delegates to the single standalone protocol implementation.
func FilesDigest(section string, es []FileEntry) ([32]byte, error) {
	return actionkey.FilesDigest(section, es)
}

// ConsumedDigest delegates to the single standalone protocol implementation.
func ConsumedDigest(es []Consumed) ([32]byte, error) { return actionkey.ConsumedDigest(es) }

// Key delegates to the single standalone protocol implementation.
func Key(a Action) ([32]byte, error) { return actionkey.Key(a) }

// KeyOfPreimage delegates to the single standalone protocol implementation.
func KeyOfPreimage(preimage []byte) [32]byte { return actionkey.KeyOfPreimage(preimage) }

// Hex delegates to the single standalone protocol implementation.
func Hex(k [32]byte) string { return actionkey.Hex(k) }

// LegacyRecipeFiles delegates to the single standalone protocol implementation.
func LegacyRecipeFiles(files []NamedFile) ([]byte, error) {
	return actionkey.LegacyRecipeFiles(files)
}

// LegacyRecipe delegates to the single standalone protocol implementation.
func LegacyRecipe(build []byte, buildWindows []byte) []byte {
	return actionkey.LegacyRecipe(build, buildWindows)
}

const EntryPackage = actionkey.EntryPackage
const EntryPath = actionkey.EntryPath
const EntryList = actionkey.EntryList
const WeakTarget = actionkey.WeakTarget
const ListFile = actionkey.ListFile
const ListLink = actionkey.ListLink
const ListDir = actionkey.ListDir

type ListingEntry = actionkey.ListingEntry
type EntryDigest = actionkey.EntryDigest

// AbsentDigest delegates to the single standalone protocol implementation.
func AbsentDigest() [32]byte { return actionkey.AbsentDigest() }

// DirectoryDigest delegates to the single standalone protocol implementation.
func DirectoryDigest() [32]byte { return actionkey.DirectoryDigest() }

// FileDigest delegates to the single standalone protocol implementation.
func FileDigest(exec bool, content [32]byte) [32]byte { return actionkey.FileDigest(exec, content) }

// LinkDigest delegates to the single standalone protocol implementation.
func LinkDigest(target string) ([32]byte, error) { return actionkey.LinkDigest(target) }

// MissingPackageDigest delegates to the single standalone protocol implementation.
func MissingPackageDigest() [32]byte { return actionkey.MissingPackageDigest() }

// NotDirectoryListingDigest delegates to the single standalone protocol implementation.
func NotDirectoryListingDigest() [32]byte { return actionkey.NotDirectoryListingDigest() }

// ListingDigest delegates to the single standalone protocol implementation.
func ListingDigest(es []ListingEntry) ([32]byte, error) { return actionkey.ListingDigest(es) }

// TracedPackageDigest delegates to the single standalone protocol implementation.
func TracedPackageDigest(own [32]byte, nested []string) ([32]byte, error) {
	return actionkey.TracedPackageDigest(own, nested)
}

// CheckEntryName delegates to the single standalone protocol implementation.
func CheckEntryName(name string) error { return actionkey.CheckEntryName(name) }

// StrongConsumed delegates to the single standalone protocol implementation.
func StrongConsumed(weak [32]byte, entries []EntryDigest) ([]Consumed, error) {
	return actionkey.StrongConsumed(weak, entries)
}

// SortedConsumed delegates to the single standalone protocol implementation.
func SortedConsumed(es []Consumed) []Consumed { return actionkey.SortedConsumed(es) }
