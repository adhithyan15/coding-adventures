// Package storageleveldbversionrecovery composes checked LevelDB manifest
// scalar, file, and compaction-pointer recovery.
package storageleveldbversionrecovery

import (
	storageleveldbcompactionpointers "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-compaction-pointers"
	storageleveldbfileversion "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-version"
	storageleveldbversionapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-apply"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbversionfileedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-file-edit"
	storageleveldbversionscalars "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars"
)

// Snapshot is one complete immutable view of manifest recovery.
type Snapshot struct {
	Counters           storageleveldbversionscalars.Counters
	Files              storageleveldbfileversion.Version
	CompactionPointers storageleveldbcompactionpointers.Pointers
}

// State is immutable in-progress manifest recovery. Copying it allows
// independent recovery branches.
type State struct {
	scalars  storageleveldbversionscalars.Accumulator
	files    storageleveldbfileversion.Version
	pointers storageleveldbcompactionpointers.Pointers
}

// New creates an empty recovery state for comparatorName.
func New(comparatorName string) State {
	// New(nil) constructs the configured seven-empty-level version.
	files, _ := storageleveldbfileversion.New(nil)
	return State{scalars: storageleveldbversionscalars.New(comparatorName), files: files}
}

// Apply returns a successor state after checking scalar metadata, preparing
// and applying file changes, then applying compact pointers. A refusal
// returns the original state.
func (state State) Apply(edit storageleveldbversionedit.Edit) (State, error) {
	scalars, err := state.scalars.Apply(edit)
	if err != nil {
		return state, err
	}
	patch, err := storageleveldbversionfileedit.Prepare(edit)
	if err != nil {
		return state, err
	}
	files, err := storageleveldbversionapply.Apply(state.files, patch)
	if err != nil {
		return state, err
	}
	pointers, err := state.pointers.Apply(edit)
	if err != nil {
		return state, err
	}
	return State{scalars: scalars, files: files, pointers: pointers}, nil
}

// Finish returns the complete recovered snapshot. Required scalar-field
// checks and their precedence are delegated to the scalar accumulator.
func (state State) Finish() (Snapshot, error) {
	counters, err := state.scalars.Finish()
	if err != nil {
		return Snapshot{}, err
	}
	return Snapshot{Counters: counters, Files: state.files, CompactionPointers: state.pointers}, nil
}
