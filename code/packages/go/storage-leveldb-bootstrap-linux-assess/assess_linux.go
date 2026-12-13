//go:build linux

package storageleveldbbootstraplinuxassess

import (
	"errors"
	"io"
	"os"

	storageleveldbbootstrapassess "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-assess"
	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	"golang.org/x/sys/unix"
)

// AssessRoot takes one locked, bounded observation of the initial namespace.
// root is borrowed only during this call. It may create the conventional LOCK
// entry while acquiring the directory lease; it never writes bootstrap data.
func AssessRoot(root *os.Root, maxManifestRecordBytes int, maxFieldBytes uint32) (Assessment, error) {
	session, err := Begin(root, maxManifestRecordBytes, maxFieldBytes)
	if err != nil {
		return Assessment{}, err
	}
	_, assessment, assessErr := readHeldSnapshot(session.state.directory, int(session.state.directory.Fd()), session.state.plan, maxManifestRecordBytes, maxFieldBytes)
	closeErr := session.Close()
	if assessErr != nil {
		return Assessment{}, assessErr
	}
	if closeErr != nil {
		return Assessment{}, closeErr
	}
	return assessment, nil
}

// Begin acquires one directory lease and an independent held directory view.
// root is borrowed only during this call. The returned session retains the
// same directory identity and lock across successive Snapshot calls.
func Begin(root *os.Root, maxManifestRecordBytes int, maxFieldBytes uint32) (*Session, error) {
	lease, err := storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		return nil, err
	}
	plan, err := storageleveldbbootstrapplan.Compose(maxManifestRecordBytes, maxFieldBytes)
	if err != nil {
		_ = lease.Close()
		return nil, err
	}
	owned, err := root.OpenRoot(".")
	if err != nil {
		_ = lease.Close()
		return nil, err
	}
	directory, err := owned.Open(".")
	if err != nil {
		_ = owned.Close()
		_ = lease.Close()
		return nil, err
	}
	return &Session{state: &sessionState{
		ownedRoot:              owned,
		directory:              directory,
		lease:                  lease,
		plan:                   plan,
		maxManifestRecordBytes: maxManifestRecordBytes,
		maxFieldBytes:          maxFieldBytes,
	}}, nil
}

// Snapshot returns detached bytes for one recognized projection while keeping
// the session's same lease and directory identity held. Unrecognized or
// oversized evidence returns a zero snapshot and ErrUnrecognized.
func (session *Session) Snapshot() (storageleveldbbootstrapassess.Snapshot, error) {
	if session == nil || session.state == nil {
		return storageleveldbbootstrapassess.Snapshot{}, ErrSessionClosed
	}
	state := session.state
	state.mu.Lock()
	defer state.mu.Unlock()
	if state.closed || state.directory == nil || state.ownedRoot == nil {
		return storageleveldbbootstrapassess.Snapshot{}, ErrSessionClosed
	}
	if _, err := state.directory.Seek(0, io.SeekStart); err != nil {
		return storageleveldbbootstrapassess.Snapshot{}, err
	}
	snapshot, assessment, err := readHeldSnapshot(state.directory, int(state.directory.Fd()), state.plan, state.maxManifestRecordBytes, state.maxFieldBytes)
	if err != nil {
		return storageleveldbbootstrapassess.Snapshot{}, err
	}
	if assessment.Projection == storageleveldbbootstrapassess.ProjectionUnrecognized {
		return storageleveldbbootstrapassess.Snapshot{}, ErrUnrecognized
	}
	return snapshot, nil
}

func readHeldSnapshot(directory *os.File, directoryFD int, plan storageleveldbbootstrapplan.Plan, maxManifestRecordBytes int, maxFieldBytes uint32) (storageleveldbbootstrapassess.Snapshot, Assessment, error) {
	directoryEntries, err := directory.ReadDir(6)
	if errors.Is(err, io.EOF) {
		err = nil
	}
	if err != nil {
		return storageleveldbbootstrapassess.Snapshot{}, Assessment{}, err
	}
	entries := make([]string, len(directoryEntries))
	for index, entry := range directoryEntries {
		entries[index] = entry.Name()
	}
	snapshot := storageleveldbbootstrapassess.Snapshot{Entries: entries}
	if len(entries) > 5 || hasForeignName(entries) {
		assessment, assessErr := storageleveldbbootstrapassess.Assess(snapshot, maxManifestRecordBytes, maxFieldBytes)
		return snapshot, assessment, assessErr
	}
	for _, name := range entries {
		var observation storageleveldbbootstrapassess.File
		var oversized bool
		switch name {
		case storageleveldbbootstrapplan.CurrentName:
			observation, oversized, err = readBoundedFile(directoryFD, name, len(plan.Current))
			snapshot.Current = observation
		case storageleveldbbootstrapplan.ManifestName:
			observation, oversized, err = readBoundedFile(directoryFD, name, len(plan.Manifest))
			snapshot.Manifest = observation
		case storageleveldbbootstrapplan.WALName:
			observation, oversized, err = readBoundedFile(directoryFD, name, len(plan.WAL))
			snapshot.WAL = observation
		case "000001.dbtmp":
			observation, oversized, err = readBoundedFile(directoryFD, name, len(plan.Current))
			snapshot.CurrentTmp = observation
		case "LOCK":
			continue
		}
		if err != nil {
			return storageleveldbbootstrapassess.Snapshot{}, Assessment{}, err
		}
		if oversized {
			return snapshot, Assessment{Projection: storageleveldbbootstrapassess.ProjectionUnrecognized}, nil
		}
	}
	assessment, assessErr := storageleveldbbootstrapassess.Assess(snapshot, maxManifestRecordBytes, maxFieldBytes)
	return snapshot, assessment, assessErr
}

func hasForeignName(entries []string) bool {
	for _, name := range entries {
		switch name {
		case "LOCK", storageleveldbbootstrapplan.CurrentName, storageleveldbbootstrapplan.ManifestName, storageleveldbbootstrapplan.WALName, "000001.dbtmp":
		default:
			return true
		}
	}
	return false
}

func readBoundedFile(directoryFD int, name string, maximumBytes int) (storageleveldbbootstrapassess.File, bool, error) {
	observation := storageleveldbbootstrapassess.File{Present: true}
	var before unix.Stat_t
	if err := unix.Fstatat(directoryFD, name, &before, unix.AT_SYMLINK_NOFOLLOW); err != nil {
		return storageleveldbbootstrapassess.File{}, false, err
	}
	if before.Mode&unix.S_IFMT != unix.S_IFREG {
		return observation, false, nil
	}
	fd, err := unix.Openat(directoryFD, name, unix.O_RDONLY|unix.O_CLOEXEC|unix.O_NOFOLLOW|unix.O_NONBLOCK, 0)
	if err != nil {
		return storageleveldbbootstrapassess.File{}, false, err
	}
	file := os.NewFile(uintptr(fd), name)
	var after unix.Stat_t
	statErr := unix.Fstat(fd, &after)
	if statErr == nil {
		statErr = verifyIdentity(before, after)
	}
	if statErr == nil && after.Mode&unix.S_IFMT != unix.S_IFREG {
		observation.Regular = false
	} else if statErr == nil {
		observation.Regular = true
		if after.Size < 0 || after.Size > int64(maximumBytes) {
			closeErr := file.Close()
			if closeErr != nil {
				return storageleveldbbootstrapassess.File{}, false, closeErr
			}
			return storageleveldbbootstrapassess.File{}, true, nil
		} else {
			observation.Data, statErr = io.ReadAll(io.LimitReader(file, int64(maximumBytes)+1))
		}
	}
	closeErr := file.Close()
	if statErr != nil {
		return storageleveldbbootstrapassess.File{}, false, statErr
	}
	if closeErr != nil {
		return storageleveldbbootstrapassess.File{}, false, closeErr
	}
	if len(observation.Data) > maximumBytes {
		return storageleveldbbootstrapassess.File{}, true, nil
	}
	return observation, false, nil
}

func verifyIdentity(before, after unix.Stat_t) error {
	if before.Dev != after.Dev || before.Ino != after.Ino {
		return ErrEntryChanged
	}
	return nil
}
