package main

import (
	"crypto/sha256"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"runtime"
	"sort"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

const boardVMBluetoothOptionalInputLimit = 1 << 20

type boardVMBluetoothOptionalSnapshot struct {
	present bool
	info    os.FileInfo
	mode    os.FileMode
	size    int64
	digest  [sha256.Size]byte
	content []byte
}

// hashBoardVMBluetoothWithOptionalRefusals is the root-aware cache boundary
// for the four optional paths that make the native controller refuse. The
// rootless repositoryInputsForPackage list remains the eight mandatory files.
func hashBoardVMBluetoothWithOptionalRefusals(
	pkg discovery.Package,
	repoRoot string,
	hash func(discovery.Package, string, []string, map[string]int64, map[string][]byte) (string, error),
) (string, error) {
	before, present, beforeRoot, err := snapshotBoardVMBluetoothOptionalInputs(repoRoot)
	if err != nil {
		return "", err
	}
	inputs := append(repositoryInputsForPackage(pkg.Name), present...)
	sort.Strings(inputs)
	limits := make(map[string]int64, len(present))
	contents := make(map[string][]byte, len(present))
	for _, path := range present {
		limits[path] = boardVMBluetoothOptionalInputLimit
		contents[path] = before[path].content
	}
	value, err := hash(pkg, repoRoot, inputs, limits, contents)
	if err != nil {
		return "", err
	}
	after, _, afterRoot, err := snapshotBoardVMBluetoothOptionalInputs(repoRoot)
	if err != nil {
		return "", err
	}
	if !os.SameFile(beforeRoot, afterRoot) {
		return "", fmt.Errorf("repository root identity changed during package hashing")
	}
	if !sameBoardVMBluetoothOptionalSnapshot(before, after) {
		return "", fmt.Errorf("BLE optional refusal input membership or identity changed during package hashing")
	}
	return value, nil
}

func snapshotBoardVMBluetoothOptionalInputs(repoRoot string) (map[string]boardVMBluetoothOptionalSnapshot, []string, os.FileInfo, error) {
	absoluteRoot, err := filepath.Abs(repoRoot)
	if err != nil {
		return nil, nil, nil, fmt.Errorf("resolve BLE optional-input root: %w", err)
	}
	rootInfo, err := inspectBoardVMBluetoothRepositoryRoot(absoluteRoot)
	if err != nil {
		return nil, nil, nil, fmt.Errorf("inspect BLE optional-input root: %w", err)
	}

	snapshots := make(map[string]boardVMBluetoothOptionalSnapshot, len(boardVMBluetoothOptionalRefusalPaths))
	present := make([]string, 0, len(boardVMBluetoothOptionalRefusalPaths))
	for _, rel := range boardVMBluetoothOptionalRefusalPaths {
		state, err := snapshotOneBoardVMBluetoothOptionalInput(absoluteRoot, rel)
		if err != nil {
			return nil, nil, nil, fmt.Errorf("inspect BLE optional input %s: %w", rel, err)
		}
		snapshots[rel] = state
		if state.present {
			present = append(present, rel)
		}
	}
	verifiedRootInfo, err := inspectBoardVMBluetoothRepositoryRoot(absoluteRoot)
	if err != nil {
		return nil, nil, nil, fmt.Errorf("reinspect BLE optional-input root: %w", err)
	}
	if !os.SameFile(rootInfo, verifiedRootInfo) {
		return nil, nil, nil, fmt.Errorf("repository root identity changed during optional input snapshot")
	}
	return snapshots, present, verifiedRootInfo, nil
}

// inspectBoardVMBluetoothRepositoryRoot validates components from the real
// filesystem anchor, then compares the lstat entry with an eager handle Stat.
// EvalSymlinks is deliberately not an identity check: Windows can canonicalize
// a valid DOS short name to a different long-name spelling.
func inspectBoardVMBluetoothRepositoryRoot(absoluteRoot string) (os.FileInfo, error) {
	if !filepath.IsAbs(absoluteRoot) {
		return nil, fmt.Errorf("BLE optional-input root is not absolute")
	}
	anchor, err := boardVMBluetoothFilesystemAnchor(absoluteRoot)
	if err != nil {
		return nil, err
	}
	if err := hasher.ValidateUnlinkedComponents(anchor, absoluteRoot); err != nil {
		return nil, fmt.Errorf("BLE optional-input root has a symlink ancestor or reparse component: %w", err)
	}
	pathInfo, err := os.Lstat(absoluteRoot)
	if err != nil {
		return nil, fmt.Errorf("BLE optional-input root is unavailable: %w", err)
	}
	if !pathInfo.IsDir() || pathInfo.Mode()&os.ModeSymlink != 0 {
		return nil, fmt.Errorf("BLE optional-input root is not an unlinked directory")
	}
	rootHandle, err := os.Open(absoluteRoot)
	if err != nil {
		return nil, fmt.Errorf("open BLE optional-input root: %w", err)
	}
	handleInfo, statErr := rootHandle.Stat()
	closeErr := rootHandle.Close()
	if statErr != nil {
		return nil, fmt.Errorf("stat opened BLE optional-input root: %w", statErr)
	}
	if closeErr != nil {
		return nil, fmt.Errorf("close opened BLE optional-input root: %w", closeErr)
	}
	if !handleInfo.IsDir() || !os.SameFile(pathInfo, handleInfo) {
		return nil, fmt.Errorf("BLE optional-input root identity changed while opening")
	}
	if err := hasher.ValidateUnlinkedComponents(anchor, absoluteRoot); err != nil {
		return nil, fmt.Errorf("BLE optional-input root has a symlink ancestor or reparse component: %w", err)
	}
	latestInfo, err := os.Lstat(absoluteRoot)
	if err != nil {
		return nil, fmt.Errorf("BLE optional-input root became unavailable: %w", err)
	}
	if !latestInfo.IsDir() || latestInfo.Mode()&os.ModeSymlink != 0 || !os.SameFile(handleInfo, latestInfo) {
		return nil, fmt.Errorf("BLE optional-input root identity changed while opening")
	}
	return handleInfo, nil
}

func boardVMBluetoothFilesystemAnchor(absolutePath string) (string, error) {
	volume := filepath.VolumeName(absolutePath)
	if volume == "" {
		if runtime.GOOS == "windows" {
			return "", fmt.Errorf("BLE optional-input root has no absolute Windows volume or share")
		}
		return string(os.PathSeparator), nil
	}
	return filepath.Clean(volume + string(os.PathSeparator)), nil
}

func snapshotOneBoardVMBluetoothOptionalInput(root, rel string) (boardVMBluetoothOptionalSnapshot, error) {
	if rel == "" || filepath.IsAbs(rel) || strings.Contains(rel, "\\") {
		return boardVMBluetoothOptionalSnapshot{}, fmt.Errorf("invalid repository-relative optional path")
	}
	clean := filepath.Clean(filepath.FromSlash(rel))
	if clean == "." || clean == ".." || strings.HasPrefix(clean, ".."+string(filepath.Separator)) {
		return boardVMBluetoothOptionalSnapshot{}, fmt.Errorf("optional path escapes repository")
	}
	current := filepath.Join(root, clean)
	parent := filepath.Dir(current)
	if err := hasher.ValidateUnlinkedComponents(root, parent); err != nil {
		return boardVMBluetoothOptionalSnapshot{}, fmt.Errorf("optional input ancestor is unavailable or linked")
	}
	info, err := os.Lstat(current)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			if ancestorErr := hasher.ValidateUnlinkedComponents(root, parent); ancestorErr != nil {
				return boardVMBluetoothOptionalSnapshot{}, fmt.Errorf("optional input ancestor is unavailable")
			}
			return boardVMBluetoothOptionalSnapshot{}, nil
		}
		return boardVMBluetoothOptionalSnapshot{}, err
	}
	if err := hasher.ValidateUnlinkedComponents(root, current); err != nil {
		return boardVMBluetoothOptionalSnapshot{}, fmt.Errorf("optional input path is linked or unavailable")
	}
	if !info.Mode().IsRegular() {
		return boardVMBluetoothOptionalSnapshot{}, fmt.Errorf("optional input is not a regular file: %s", current)
	}
	if info.Size() < 0 || info.Size() > boardVMBluetoothOptionalInputLimit {
		return boardVMBluetoothOptionalSnapshot{}, fmt.Errorf("optional input exceeds %d bytes", boardVMBluetoothOptionalInputLimit)
	}
	file, err := os.Open(current)
	if err != nil {
		return boardVMBluetoothOptionalSnapshot{}, err
	}
	opened, statErr := file.Stat()
	if statErr != nil {
		_ = file.Close()
		return boardVMBluetoothOptionalSnapshot{}, statErr
	}
	if !opened.Mode().IsRegular() || !os.SameFile(info, opened) || !sameOptionalFileVersion(info, opened) {
		_ = file.Close()
		return boardVMBluetoothOptionalSnapshot{}, fmt.Errorf("optional input changed before bounded read")
	}
	data, readErr := io.ReadAll(io.LimitReader(file, boardVMBluetoothOptionalInputLimit+1))
	openedAfterRead, descriptorStatErr := file.Stat()
	closeErr := file.Close()
	if readErr != nil {
		return boardVMBluetoothOptionalSnapshot{}, readErr
	}
	if closeErr != nil {
		return boardVMBluetoothOptionalSnapshot{}, closeErr
	}
	if descriptorStatErr != nil {
		return boardVMBluetoothOptionalSnapshot{}, descriptorStatErr
	}
	if !os.SameFile(opened, openedAfterRead) || !sameOptionalFileVersion(opened, openedAfterRead) ||
		int64(len(data)) != openedAfterRead.Size() {
		return boardVMBluetoothOptionalSnapshot{}, fmt.Errorf("optional input changed during bounded read")
	}
	if len(data) > boardVMBluetoothOptionalInputLimit {
		return boardVMBluetoothOptionalSnapshot{}, fmt.Errorf("optional input exceeds %d bytes", boardVMBluetoothOptionalInputLimit)
	}
	after, err := os.Lstat(current)
	if err != nil {
		return boardVMBluetoothOptionalSnapshot{}, err
	}
	if !os.SameFile(info, after) || !sameOptionalFileVersion(info, after) {
		return boardVMBluetoothOptionalSnapshot{}, fmt.Errorf("optional input identity changed during bounded read")
	}
	return boardVMBluetoothOptionalSnapshot{
		present: true, info: after, mode: after.Mode(), size: int64(len(data)), digest: sha256.Sum256(data), content: data,
	}, nil
}

func sameOptionalFileVersion(before, after os.FileInfo) bool {
	return before.Mode() == after.Mode() && before.Size() == after.Size() && before.ModTime().Equal(after.ModTime())
}

func sameBoardVMBluetoothOptionalSnapshot(before, after map[string]boardVMBluetoothOptionalSnapshot) bool {
	if len(before) != len(after) {
		return false
	}
	for path, left := range before {
		right, ok := after[path]
		if !ok || left.present != right.present {
			return false
		}
		if !left.present {
			continue
		}
		if left.mode != right.mode || left.size != right.size || left.digest != right.digest ||
			left.info == nil || right.info == nil || !os.SameFile(left.info, right.info) ||
			!sameOptionalFileVersion(left.info, right.info) {
			return false
		}
	}
	return true
}
