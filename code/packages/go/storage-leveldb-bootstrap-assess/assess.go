// Package storageleveldbbootstrapassess classifies bounded materialized
// projections of the initial LevelDB bootstrap namespace without I/O.
package storageleveldbbootstrapassess

import (
	"bytes"

	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
)

// File is one detached file observation. An absent file has zero fields
// (Present=false, Regular=false, Data=nil). Data is consulted only when Present
// and Regular are both true. The caller owns Data for the duration of Assess.
type File struct {
	Present bool
	Regular bool
	Data    []byte
}

// Snapshot is one caller-supplied namespace observation. Entries is the
// directory listing, including LOCK and each present bootstrap basename.
type Snapshot struct {
	Entries    []string
	Current    File
	Manifest   File
	WAL        File
	CurrentTmp File
}

// Projection describes the only accepted materialized file-set prefixes.
// Barrier implications are conditional on these bytes having been produced by
// the canonical publisher and surviving its stated crash model; bytes alone
// cannot prove operation provenance or a completed sync.
type Projection uint8

const (
	// ProjectionUnrecognized is the zero value and fails closed.
	ProjectionUnrecognized Projection = iota
	// ProjectionEmpty means LOCK is the only listed entry.
	ProjectionEmpty
	// ProjectionManifestBytesPrefix allows only a canonical manifest byte prefix;
	// no file or namespace sync has yet been proved by file-set evidence.
	ProjectionManifestBytesPrefix
	// ProjectionManifestComplete has the complete manifest, which may be before or
	// after its file sync because no later file is evidence of barrier progress.
	ProjectionManifestComplete
	// ProjectionManifestAndEmptyWAL conditionally implies manifest sync/close
	// preceded WAL creation; WAL sync and directory sync are not established.
	ProjectionManifestAndEmptyWAL
	// ProjectionCurrentTempPrefix conditionally implies manifest/WAL sync and
	// initial namespace sync preceded staging creation; temp bytes may be partial.
	ProjectionCurrentTempPrefix
	// ProjectionCurrentPublished matches the result of atomic publication;
	// final directory sync completion is not established.
	ProjectionCurrentPublished
)

// Assessment reports one exact admitted projection. Unrecognized is
// deliberately fail-closed and never authorizes retry or cleanup.
type Assessment struct{ Projection Projection }

// String returns the stable projection tag used by bounded model corpora.
func (projection Projection) String() string {
	switch projection {
	case ProjectionEmpty:
		return "Empty"
	case ProjectionManifestBytesPrefix:
		return "ManifestBytesPrefix"
	case ProjectionManifestComplete:
		return "ManifestComplete"
	case ProjectionManifestAndEmptyWAL:
		return "ManifestAndEmptyWAL"
	case ProjectionCurrentTempPrefix:
		return "CurrentTempBytesPrefix"
	case ProjectionCurrentPublished:
		return "CurrentPublished"
	default:
		return "Unrecognized"
	}
}

// Assess compares a detached snapshot with one canonical bootstrap plan.
// Only exact ordered projections are recognized. Partial bytes are admitted
// only for MANIFEST before WAL creation and the staging CURRENT after the
// manifest and empty WAL stages. A published CURRENT must be complete because
// the canonical publisher renames a fully written, synced, and closed staging
// file. Such stage inferences are conditional on that publisher and crash
// model; this pure function classifies supplied bytes but cannot prove sync or
// provenance.
func Assess(snapshot Snapshot, maxManifestRecordBytes int, maxFieldBytes uint32) (Assessment, error) {
	plan, err := storageleveldbbootstrapplan.Compose(maxManifestRecordBytes, maxFieldBytes)
	if err != nil {
		return Assessment{}, err
	}
	if !consistent(snapshot) {
		return Assessment{Projection: ProjectionUnrecognized}, nil
	}
	if !snapshot.Manifest.Present && !snapshot.WAL.Present && !snapshot.CurrentTmp.Present && !snapshot.Current.Present {
		return Assessment{Projection: ProjectionEmpty}, nil
	}
	if snapshot.Current.Present {
		if snapshot.CurrentTmp.Present || !snapshot.Manifest.Present || !snapshot.WAL.Present {
			return Assessment{Projection: ProjectionUnrecognized}, nil
		}
		if bytes.Equal(snapshot.Manifest.Data, plan.Manifest) && len(snapshot.WAL.Data) == 0 && bytes.Equal(snapshot.Current.Data, plan.Current) {
			return Assessment{Projection: ProjectionCurrentPublished}, nil
		}
		return Assessment{Projection: ProjectionUnrecognized}, nil
	}
	if snapshot.CurrentTmp.Present {
		if !hasCanonicalDataFiles(snapshot, plan) || !prefixOf(snapshot.CurrentTmp.Data, plan.Current) {
			return Assessment{Projection: ProjectionUnrecognized}, nil
		}
		return Assessment{Projection: ProjectionCurrentTempPrefix}, nil
	}
	if snapshot.WAL.Present {
		if !hasCanonicalDataFiles(snapshot, plan) {
			return Assessment{Projection: ProjectionUnrecognized}, nil
		}
		return Assessment{Projection: ProjectionManifestAndEmptyWAL}, nil
	}
	if snapshot.Manifest.Present && prefixOf(snapshot.Manifest.Data, plan.Manifest) {
		if len(snapshot.Manifest.Data) == len(plan.Manifest) {
			return Assessment{Projection: ProjectionManifestComplete}, nil
		}
		return Assessment{Projection: ProjectionManifestBytesPrefix}, nil
	}
	return Assessment{Projection: ProjectionUnrecognized}, nil
}

func prefixOf(data, canonical []byte) bool {
	return len(data) <= len(canonical) && bytes.Equal(data, canonical[:len(data)])
}

func hasCanonicalDataFiles(snapshot Snapshot, plan storageleveldbbootstrapplan.Plan) bool {
	return snapshot.Manifest.Present && snapshot.WAL.Present && bytes.Equal(snapshot.Manifest.Data, plan.Manifest) && len(snapshot.WAL.Data) == 0
}

func consistent(snapshot Snapshot) bool {
	if len(snapshot.Entries) > 5 {
		return false
	}
	seen := make(map[string]bool, len(snapshot.Entries))
	for _, name := range snapshot.Entries {
		switch name {
		case "LOCK", storageleveldbbootstrapplan.CurrentName, storageleveldbbootstrapplan.ManifestName, storageleveldbbootstrapplan.WALName, "000001.dbtmp":
		default:
			return false
		}
		if seen[name] {
			return false
		}
		seen[name] = true
	}
	if !seen["LOCK"] || seen[storageleveldbbootstrapplan.CurrentName] != snapshot.Current.Present || seen[storageleveldbbootstrapplan.ManifestName] != snapshot.Manifest.Present || seen[storageleveldbbootstrapplan.WALName] != snapshot.WAL.Present || seen["000001.dbtmp"] != snapshot.CurrentTmp.Present {
		return false
	}
	for _, file := range []File{snapshot.Current, snapshot.Manifest, snapshot.WAL, snapshot.CurrentTmp} {
		if file.Present && !file.Regular || !file.Present && (file.Regular || file.Data != nil) {
			return false
		}
	}
	return true
}
