//go:build linux && amd64

package main

import (
	"bytes"
	"debug/elf"
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"syscall"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativecapture"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/sandbox"
)

// minimalStaticELF is a small ELF64 executable image with one executable
// PT_LOAD and no interpreter or dynamic table. Tests use it as pinned bytes;
// it is profiled and copied but never launched.
func minimalStaticELF() []byte {
	const header, program = 64, 56
	b := make([]byte, header+program)
	copy(b, []byte{0x7f, 'E', 'L', 'F', 2, 1, 1})
	b[16], b[17] = byte(elf.ET_EXEC), byte(elf.ET_EXEC>>8)
	binary.LittleEndian.PutUint16(b[18:20], uint16(elf.EM_X86_64))
	binary.LittleEndian.PutUint32(b[20:24], 1)
	binary.LittleEndian.PutUint64(b[24:32], 0x400070)
	binary.LittleEndian.PutUint64(b[32:40], header)
	binary.LittleEndian.PutUint16(b[52:54], header)
	binary.LittleEndian.PutUint16(b[54:56], program)
	binary.LittleEndian.PutUint16(b[56:58], 1)
	binary.LittleEndian.PutUint32(b[64:68], uint32(elf.PT_LOAD))
	binary.LittleEndian.PutUint32(b[68:72], uint32(elf.PF_R|elf.PF_X))
	binary.LittleEndian.PutUint64(b[72:80], 0)
	binary.LittleEndian.PutUint64(b[80:88], 0x400000)
	binary.LittleEndian.PutUint64(b[96:104], uint64(len(b)))
	binary.LittleEndian.PutUint64(b[104:112], uint64(len(b)))
	binary.LittleEndian.PutUint64(b[112:120], 0x1000)
	return b
}

func nativeTestLayout(t *testing.T) *nativeLayout {
	t.Helper()
	home, err := nativeUserHome()
	if err != nil {
		t.Fatal(err)
	}
	base, err := os.MkdirTemp(home, ".kiln-n2-stage-")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(base) })
	l, err := createNativeLayout(base, t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = l.CloseDescriptors() })
	return l
}

func TestNativeHomeTrustUsesCandidateAndChecksEveryAncestor(t *testing.T) {
	base, err := nativeUserHome()
	if err != nil {
		t.Fatal(err)
	}
	parent, err := os.MkdirTemp(base, ".kiln-n2-home-trust-")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(parent) })
	alt := filepath.Join(parent, "alternate-home")
	if err := os.Mkdir(alt, 0o700); err != nil {
		t.Fatal(err)
	}
	t.Setenv("HOME", alt)
	candidate, err := nativeUserHome()
	if err != nil || candidate != alt {
		t.Fatalf("home candidate=%q err=%v", candidate, err)
	}
	fd, clean, err := openTrustedNativeHome(candidate)
	if err != nil {
		t.Fatalf("private HOME override rejected: %v", err)
	}
	if clean != filepath.Clean(alt) {
		t.Fatalf("canonical candidate=%q", clean)
	}
	if err := syscall.Close(fd); err != nil {
		t.Fatal(err)
	}
	t.Setenv("HOME", "")
	if _, err := nativeUserHome(); err == nil {
		t.Fatal("missing HOME candidate fell back to account lookup")
	}

	writable := filepath.Join(parent, "writable-ancestor")
	if err := os.Mkdir(writable, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.Chmod(writable, 0o777); err != nil {
		t.Fatal(err)
	}
	unsafeHome := filepath.Join(writable, "home")
	if err := os.Mkdir(unsafeHome, 0o700); err != nil {
		t.Fatal(err)
	}
	if _, _, err := openTrustedNativeHome(unsafeHome); err == nil {
		t.Fatal("group/world writable ancestor was trusted")
	}
	link := filepath.Join(parent, "home-link")
	if err := os.Symlink(alt, link); err != nil {
		t.Fatal(err)
	}
	if _, _, err := openTrustedNativeHome(link); err == nil {
		t.Fatal("symlink home candidate was trusted")
	}
	if _, _, err := openTrustedNativeHome(parent + "/../alternate-home"); err == nil {
		t.Fatal("raw parent traversal in home candidate was normalized")
	}
	rootFD, err := syscall.Open("/", syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer syscall.Close(rootFD)
	if err := verifyNativePathAncestor(rootFD); err != nil {
		t.Fatalf("trusted root-owned non-writable ancestor rejected: %v", err)
	}
}

func TestNativeStaticProfileAndStagedDigestBoundaries(t *testing.T) {
	data := minimalStaticELF()
	if err := checkNativeStaticELF(data); err != nil {
		t.Fatalf("valid static image refused: %v", err)
	}

	l := nativeTestLayout(t)
	toolDir := l.dir("tools")
	path, identity, err := stageNativeExecutable(toolDir, l.ToolsPath, "fixture", data, nativeDigest(data), int64(len(data)))
	if err != nil {
		t.Fatalf("exact size staging failed: %v", err)
	}
	if path != filepath.Join(l.ToolsPath, "fixture") || identity.Ino == 0 {
		t.Fatalf("staged path=%q", path)
	}
	if _, _, err := stageNativeExecutable(toolDir, l.ToolsPath, "too-small", data, nativeDigest(data), int64(len(data)-1)); err == nil {
		t.Fatal("limit plus one accepted")
	}
	if _, _, err := stageNativeExecutable(toolDir, l.ToolsPath, "wrong-digest", data, strings.Repeat("0", 64), int64(len(data))); err == nil {
		t.Fatal("staged digest mismatch accepted")
	}
}

func TestNativeELFProfileRejectsMalformedAndDynamicFixtures(t *testing.T) {
	base := minimalStaticELF()
	mutate16 := func(offset int, value uint16) func([]byte) []byte {
		return func(b []byte) []byte { binary.LittleEndian.PutUint16(b[offset:offset+2], value); return b }
	}
	mutate32 := func(offset int, value uint32) func([]byte) []byte {
		return func(b []byte) []byte { binary.LittleEndian.PutUint32(b[offset:offset+4], value); return b }
	}
	mutate64 := func(offset int, value uint64) func([]byte) []byte {
		return func(b []byte) []byte { binary.LittleEndian.PutUint64(b[offset:offset+8], value); return b }
	}
	for _, tc := range []struct {
		name   string
		mutate func([]byte) []byte
	}{
		{"PIE ET_DYN", mutate16(16, uint16(elf.ET_DYN))},
		{"wrong machine", mutate16(18, 3)},
		{"unsupported ABI", func(b []byte) []byte { b[7] = 9; return b }},
		{"old ident version", func(b []byte) []byte { b[6] = 0; return b }},
		{"old ELF version", mutate32(20, 0)},
		{"PT_DYNAMIC without section table", mutate32(64, uint32(elf.PT_DYNAMIC))},
		{"PT_INTERP", mutate32(64, uint32(elf.PT_INTERP))},
		{"extended program header count", mutate16(56, 0xffff)},
		{"zero program header count", mutate16(56, 0)},
		{"wrong program entry size", mutate16(54, 48)},
		{"program table before ELF header", mutate64(32, 0)},
		{"program table offset overflow", mutate64(32, ^uint64(0)-20)},
		{"truncated program table", func(b []byte) []byte { return b[:len(b)-1] }},
		{"truncated ELF header", func(b []byte) []byte { return b[:63] }},
		{"load file range outside bytes", mutate64(72, uint64(len(base)-1))},
		{"load file size exceeds memory size", mutate64(104, 1)},
		{"load virtual range overflow", func(b []byte) []byte { binary.LittleEndian.PutUint64(b[80:88], ^uint64(0)-8); return b }},
		{"invalid load alignment", mutate64(112, 3)},
		{"entry outside executable file bytes", mutate64(24, 0x500000)},
		{"nonexecutable entry segment", mutate32(68, uint32(elf.PF_R))},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture := tc.mutate(append([]byte(nil), base...))
			if err := checkNativeStaticELF(fixture); err == nil {
				t.Fatal("invalid ELF profile accepted")
			}
		})
	}
	// Section metadata is not part of the admission profile. This file has no
	// section table, and deliberately nonsensical section offsets remain ignored.
	sectionless := append([]byte(nil), base...)
	binary.LittleEndian.PutUint64(sectionless[40:48], ^uint64(0))
	binary.LittleEndian.PutUint16(sectionless[58:60], 0xffff)
	if err := checkNativeStaticELF(sectionless); err != nil {
		t.Fatalf("optional section metadata affected admission: %v", err)
	}
	lowAlignment := append([]byte(nil), base...)
	binary.LittleEndian.PutUint64(lowAlignment[112:120], 1)
	if err := checkNativeStaticELF(lowAlignment); err != nil {
		t.Fatalf("page-congruent PT_LOAD with low p_align was rejected: %v", err)
	}
	lowAlignmentMismatch := append([]byte(nil), base...)
	binary.LittleEndian.PutUint64(lowAlignmentMismatch[72:80], 1)
	binary.LittleEndian.PutUint64(lowAlignmentMismatch[96:104], uint64(len(base)-1))
	binary.LittleEndian.PutUint64(lowAlignmentMismatch[104:112], uint64(len(base)-1))
	binary.LittleEndian.PutUint64(lowAlignmentMismatch[112:120], 1)
	if err := checkNativeStaticELF(lowAlignmentMismatch); err == nil || !strings.Contains(err.Error(), "page-congruent") {
		t.Fatalf("low-alignment page mismatch error=%v", err)
	}
	// These logical ranges are disjoint, but their 4 KiB mappings overlap;
	// the second, non-executable map could replace the entry page.
	pageOverlap := append(append([]byte(nil), base...), make([]byte, 56)...)
	binary.LittleEndian.PutUint16(pageOverlap[56:58], 2)
	second := pageOverlap[120:176]
	binary.LittleEndian.PutUint32(second[0:4], uint32(elf.PT_LOAD))
	binary.LittleEndian.PutUint32(second[4:8], uint32(elf.PF_R))
	binary.LittleEndian.PutUint64(second[8:16], 120)
	binary.LittleEndian.PutUint64(second[16:24], 0x400078)
	binary.LittleEndian.PutUint64(second[32:40], 56)
	binary.LittleEndian.PutUint64(second[40:48], 56)
	binary.LittleEndian.PutUint64(second[48:56], 1)
	if err := checkNativeStaticELF(pageOverlap); err == nil || !strings.Contains(err.Error(), "overlap") {
		t.Fatalf("page-tail overlap error=%v", err)
	}
}

func readCurrentExecutable(t *testing.T) []byte {
	t.Helper()
	b, err := os.ReadFile("/proc/self/exe")
	if err != nil {
		t.Fatal(err)
	}
	return b
}

func TestStageCurrentNativeExecutableFreezesTrustedImage(t *testing.T) {
	l := nativeTestLayout(t)
	data := readCurrentExecutable(t)
	profileErr := checkNativeStaticELF(data)
	path, digest, size, identity, err := stageCurrentNativeExecutable(l)
	if profileErr != nil {
		if err == nil {
			t.Fatal("unsupported running image was staged")
		}
		return
	}
	if err != nil {
		t.Fatalf("supported running image failed to stage: %v", err)
	}
	if size != int64(len(data)) || digest != nativeDigest(data) || path != filepath.Join(l.RunnerPath, "kiln") || identity.Ino == 0 {
		t.Fatalf("staged runner=(%q,%q,%d,%+v)", path, digest, size, identity)
	}
}

func TestNativePinnedToolAggregateIncludesRunner(t *testing.T) {
	l := nativeTestLayout(t)
	data := minimalStaticELF()
	input := filepath.Join(t.TempDir(), "fixture")
	if err := os.WriteFile(input, data, 0o500); err != nil {
		t.Fatal(err)
	}
	pin := nativeToolPin{Name: "fixture", SHA256: nativeDigest(data), Path: input}
	nearLimit := maxNativeExecutableTotalBytes - int64(len(data))
	tools, total, err := stageNativePinnedTools(l, []nativeToolPin{pin}, nearLimit)
	if err != nil {
		t.Fatalf("exact aggregate limit failed: %v", err)
	}
	if total != maxNativeExecutableTotalBytes || len(tools) != 1 {
		t.Fatalf("total=%d tools=%d", total, len(tools))
	}
	_, _, err = stageNativePinnedTools(l, []nativeToolPin{{Name: "other", SHA256: nativeDigest(data), Path: input}}, nearLimit+1)
	if err == nil {
		t.Fatal("aggregate limit plus one accepted")
	}
}

func TestNativeLayoutPreflightsRelativeCheckoutAndRejectsOverlapBeforeMkdir(t *testing.T) {
	home, err := nativeUserHome()
	if err != nil {
		t.Fatal(err)
	}
	base, err := os.MkdirTemp(home, ".kiln-n2-layout-preflight-")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(base) })
	relative, err := createNativeLayout(base, ".")
	if err != nil {
		t.Fatalf("relative current-directory checkout was not canonicalized: %v", err)
	}
	if err := relative.CloseDescriptors(); err != nil {
		t.Fatal(err)
	}
	homeFD, _, err := openTrustedNativeHome(base)
	if err != nil {
		t.Fatal(err)
	}
	if err := preflightNativeDataPath(homeFD); err != nil {
		t.Fatalf("existing private data path failed preflight: %v", err)
	}
	if err := syscall.Close(homeFD); err != nil {
		t.Fatal(err)
	}
	checkout := filepath.Join(base, "checkout")
	privateHome := filepath.Join(checkout, "home")
	if err := os.MkdirAll(privateHome, 0o700); err != nil {
		t.Fatal(err)
	}
	if _, err := createNativeLayout(privateHome, checkout); err == nil || !strings.Contains(err.Error(), "overlaps checkout") {
		t.Fatalf("overlapping checkout error=%v", err)
	}
	if _, err := os.Lstat(filepath.Join(privateHome, ".local")); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("rejected location created an ancestor: %v", err)
	}
}

func TestNativeKnownUnstartedCleanupRemovesOnlyHeldRunTree(t *testing.T) {
	l := nativeTestLayout(t)
	external := filepath.Join(t.TempDir(), "sentinel")
	if err := os.WriteFile(external, []byte("outside"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(filepath.Join(l.ControlPath, "nested"), 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(l.ControlPath, "nested", "sealed.json"), []byte("private"), 0o400); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(external, filepath.Join(l.ControlPath, "external-link")); err != nil {
		t.Fatal(err)
	}
	rootPath, runID := l.RootPath, l.RunID
	if err := cleanupNativeLayout(l); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Lstat(rootPath); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("known run %s still exists: %v", runID, err)
	}
	if b, err := os.ReadFile(external); err != nil || string(b) != "outside" {
		t.Fatalf("cleanup followed staging symlink: bytes=%q err=%v", b, err)
	}
}

func TestNativeCleanupFailureReportsRunIDAndPreservesUnknownName(t *testing.T) {
	l := nativeTestLayout(t)
	runID := l.RunID
	renamed := filepath.Join(filepath.Dir(l.RootPath), "renamed-run")
	if err := os.Rename(l.RootPath, renamed); err != nil {
		t.Fatal(err)
	}
	err := cleanupNativeLayout(l)
	if err == nil || !strings.Contains(err.Error(), runID) {
		t.Fatalf("cleanup error did not report run ID %q: %v", runID, err)
	}
	if _, err := os.Stat(renamed); err != nil {
		t.Fatalf("unexpectedly removed renamed residue: %v", err)
	}
}

func TestNativeCleanupErrorNamesRunAndRemovesKnownSetup(t *testing.T) {
	l := nativeTestLayout(t)
	rootPath, runID := l.RootPath, l.RunID
	err := cleanupNativeLayoutError(l, errors.New("child-directory fixture failure"))
	if err == nil || !strings.Contains(err.Error(), runID) || !strings.Contains(err.Error(), "child-directory fixture failure") {
		t.Fatalf("setup cleanup error=%v", err)
	}
	if _, err := os.Lstat(rootPath); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("known setup residue remains: %v", err)
	}
}

func TestNativeLayoutCleanupFailureCarriesRunIDThroughAdmission(t *testing.T) {
	l := nativeTestLayout(t)
	runID := l.RunID
	rootPath := l.RootPath
	renamed := filepath.Join(filepath.Dir(rootPath), "renamed-cleanup-residue")
	if err := os.Rename(rootPath, renamed); err != nil {
		t.Fatal(err)
	}
	err := cleanupNativeLayoutError(l, errors.New("partial layout setup"))
	var cleanupFailure *nativeLayoutCleanupFailure
	if !errors.As(err, &cleanupFailure) || cleanupFailure.RunID != runID {
		t.Fatalf("typed cleanup failure=%+v err=%v, want retained run ID %q", cleanupFailure, err, runID)
	}
	var failure *nativeBuildFailure
	if mapped := nativeLayoutPreparationFailure(err); !errors.As(mapped, &failure) || failure.Code != "CLEANUP" || failure.RunID != runID {
		t.Fatalf("mapped failure=%+v err=%v, want CLEANUP with run ID %q", failure, mapped, runID)
	}
	var diagnostic strings.Builder
	writeNativeBuildDiagnostic(&diagnostic, failure)
	if want := fmt.Sprintf("kiln: CLEANUP [run=%s]\n", runID); diagnostic.String() != want {
		t.Fatalf("diagnostic=%q want=%q", diagnostic.String(), want)
	}
	if _, err := os.Stat(renamed); err != nil {
		t.Fatalf("cleanup failure removed unknown renamed residue: %v", err)
	}
	if err := os.RemoveAll(renamed); err != nil {
		t.Fatal(err)
	}
}

func TestNativeInitialRunOwnerFailurePreservesSentinelAndReportsRunID(t *testing.T) {
	runsPath := t.TempDir()
	const runID = "0123456789abcdef"
	runPath := filepath.Join(runsPath, runID)
	if err := os.Mkdir(runPath, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.Chmod(runPath, 0o777); err != nil {
		t.Fatal(err)
	}
	const sentinel = "preserve unknown initial owner"
	if err := os.WriteFile(filepath.Join(runPath, "sentinel"), []byte(sentinel), 0o600); err != nil {
		t.Fatal(err)
	}
	runsFD, err := syscall.Open(runsPath, syscall.O_RDONLY|syscall.O_DIRECTORY|syscall.O_CLOEXEC, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer syscall.Close(runsFD)
	runFD, _, err := openVerifiedInitialNativeRunRoot(runsFD, runID)
	if err == nil {
		_ = syscall.Close(runFD)
		t.Fatal("unsafe initial run directory was accepted")
	}
	mapped := nativeLayoutPreparationFailure(err)
	var failure *nativeBuildFailure
	if !errors.As(mapped, &failure) || failure.Code != "CLEANUP" || failure.RunID != runID {
		t.Fatalf("mapped initial ownership failure=%+v; want CLEANUP with run ID %q", failure, runID)
	}
	var diagnostic strings.Builder
	writeNativeBuildDiagnostic(&diagnostic, failure)
	if want := "kiln: CLEANUP [run=" + runID + "]\n"; diagnostic.String() != want {
		t.Fatalf("diagnostic=%q want=%q", diagnostic.String(), want)
	}
	if got, err := os.ReadFile(filepath.Join(runPath, "sentinel")); err != nil || string(got) != sentinel {
		t.Fatalf("unknown-owner sentinel changed: got=%q err=%v", got, err)
	}
}

func TestNativeLayoutCleanupPreservesReplacedPhaseDirectoryAndContents(t *testing.T) {
	l := nativeTestLayout(t)
	runID := l.RunID
	originalPath := l.BuildPath
	originalSentinel := filepath.Join(originalPath, "original.sentinel")
	if err := os.WriteFile(originalSentinel, []byte("held build contents"), 0o600); err != nil {
		t.Fatal(err)
	}
	movedPath := filepath.Join(l.RootPath, "detached-build")
	if err := os.Rename(originalPath, movedPath); err != nil {
		t.Fatal(err)
	}
	originalSentinel = filepath.Join(movedPath, "original.sentinel")
	if err := os.Mkdir(originalPath, 0o700); err != nil {
		t.Fatal(err)
	}
	replacementSentinel := filepath.Join(originalPath, "replacement.sentinel")
	if err := os.WriteFile(replacementSentinel, []byte("replacement contents"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := l.VerifyPathIdentities(); err == nil {
		t.Fatal("rebound build pathname passed the pre-cleanup identity check")
	}
	err := cleanupPreparedNativeRun(&nativePreparedRun{Layout: l})
	if err == nil || !strings.Contains(err.Error(), runID) {
		t.Fatalf("cleanup error=%v, want retained run ID %q", err, runID)
	}
	for _, sentinel := range []string{originalSentinel, replacementSentinel} {
		if b, readErr := os.ReadFile(sentinel); readErr != nil || len(b) == 0 {
			t.Fatalf("cleanup removed or changed sentinel %q: bytes=%q err=%v", sentinel, b, readErr)
		}
	}
}

func TestNativeLayoutCleanupPreservesUnexpectedTopLevelDirectory(t *testing.T) {
	l := nativeTestLayout(t)
	runID := l.RunID
	knownSentinel := filepath.Join(l.BuildPath, "known.sentinel")
	if err := os.WriteFile(knownSentinel, []byte("known subtree"), 0o600); err != nil {
		t.Fatal(err)
	}
	unexpected := filepath.Join(l.RootPath, "unlisted-private-dir")
	if err := os.Mkdir(unexpected, 0o700); err != nil {
		t.Fatal(err)
	}
	unexpectedSentinel := filepath.Join(unexpected, "unrelated.sentinel")
	if err := os.WriteFile(unexpectedSentinel, []byte("unowned contents"), 0o600); err != nil {
		t.Fatal(err)
	}
	err := cleanupNativeLayout(l)
	if err == nil || !strings.Contains(err.Error(), runID) {
		t.Fatalf("cleanup error=%v, want run ID %q", err, runID)
	}
	for _, sentinel := range []string{knownSentinel, unexpectedSentinel} {
		if b, readErr := os.ReadFile(sentinel); readErr != nil || len(b) == 0 {
			t.Fatalf("preflight cleanup removed %q: bytes=%q err=%v", sentinel, b, readErr)
		}
	}
	if _, err := os.Stat(l.RootPath); err != nil {
		t.Fatalf("cleanup removed run root after unknown entry: %v", err)
	}
}

func TestNativeLayoutCleanupReadsDirectoryNamesInBoundedBatches(t *testing.T) {
	l := nativeTestLayout(t)
	rootPath := l.RootPath
	for i := 0; i < 257; i++ {
		name := filepath.Join(l.BuildPath, fmt.Sprintf("entry-%03d", i))
		if err := os.WriteFile(name, []byte("scratch"), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	nested := filepath.Join(l.TestPath, "nested")
	if err := os.Mkdir(nested, 0o700); err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 7; i++ {
		name := filepath.Join(nested, fmt.Sprintf("nested-%d", i))
		if err := os.WriteFile(name, []byte("nested scratch"), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	if err := cleanupNativeLayout(l); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Lstat(rootPath); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("bounded cleanup left run tree behind: %v", err)
	}
}

func TestNativePathPreflightErrorsFailClosed(t *testing.T) {
	if _, err := nativePathsOverlap("relative", "/tmp"); err == nil {
		t.Fatal("relative overlap path silently compared")
	}
	if err := checkNativeStageLocation("/var/tmp/private", "/workspace"); err == nil {
		t.Fatal("fixed scratch overlap accepted")
	}
	if err := checkNativeStageLocation("/private\nbase", "/workspace"); err == nil {
		t.Fatal("control path accepted")
	}
	if err := checkNativeStageLocation("/private/stage", "/workspace,colon:repo"); err != nil {
		t.Fatalf("clean checkout containing config separators was rejected: %v", err)
	}
	if err := checkNativeStageLocation("/private/stage:local", "/workspace"); err == nil {
		t.Fatal("configuration separator in staging path was accepted")
	}
}

func TestPrepareNativeRunCleansFailedUnstartedRun(t *testing.T) {
	root := t.TempDir()
	pkg := filepath.Join(root, "demo")
	if err := os.MkdirAll(pkg, 0o700); err != nil {
		t.Fatal(err)
	}
	build := "kiln 1\napp:\n  tools: (fixture)\n  build:\n    fixture build\n  test:\n    fixture test\n"
	if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build), 0o600); err != nil {
		t.Fatal(err)
	}
	base, err := nativeUserHome()
	if err != nil {
		t.Fatal(err)
	}
	home, err := os.MkdirTemp(base, ".kiln-n2-cleanup-")
	if err != nil {
		t.Fatal(err)
	}
	defer os.RemoveAll(home)
	raw := []string{"fixture=" + strings.Repeat("a", 64) + "@" + filepath.Join(home, "missing-tool")}
	if _, err := prepareNativeRun(root, "demo", home, raw); err == nil {
		t.Fatal("missing caller tool was admitted")
	}
	runs := filepath.Join(home, ".local", "share", "kiln", "native-n2", "runs")
	entries, err := os.ReadDir(runs)
	if err != nil {
		t.Fatal(err)
	}
	if len(entries) != 0 {
		t.Fatalf("failed unstarted run left residue: %v", entries)
	}
}

func TestNativeToolPinParsingAndWorstCaseReceipt(t *testing.T) {
	path := filepath.Join(t.TempDir(), "tool")
	digest := strings.Repeat("a", 64)
	pins, err := parseNativeToolPins([]string{"compiler=" + digest + "@" + path}, []string{"compiler"})
	if err != nil || len(pins) != 1 || pins[0].Path != path {
		t.Fatalf("pins=%+v err=%v", pins, err)
	}
	for _, raw := range [][]string{{}, {"extra=" + digest + "@" + path}, {"compiler=" + strings.ToUpper(digest) + "@" + path}, {"compiler=" + digest + "@" + path, "compiler=" + digest + "@" + path}} {
		if _, err := parseNativeToolPins(raw, []string{"compiler"}); err == nil {
			t.Fatalf("invalid pins accepted: %q", raw)
		}
	}
	plan := NativePlan{Package: ".", Target: "app", Tools: []string{"compiler"}, Outputs: []string{"out"}, Phases: []NativePlanPhase{{Name: "build", Steps: []NativePlanStep{{Kind: "tool", Name: "compiler"}}}, {Name: "test", Steps: []NativePlanStep{{Kind: "tool", Name: "compiler"}}}}}
	worst, err := nativeReceiptWorstCase(plan)
	if err != nil {
		t.Fatal(err)
	}
	if err := checkNativeReceiptBudget(plan, len(worst)); err != nil {
		t.Fatalf("exact receipt limit: %v", err)
	}
	if err := checkNativeReceiptBudget(plan, len(worst)-1); err == nil {
		t.Fatal("receipt limit plus one accepted")
	}
}

func TestNativeReceiptEmptyArraysAndReservedOutputAdmission(t *testing.T) {
	builtinOnly := NativePlan{Package: ".", Target: "app", Phases: []NativePlanPhase{{Name: "build"}, {Name: "test", Steps: []NativePlanStep{{Kind: "builtin", Name: "mkdir", Argv: []string{"out"}}}}}}
	got, err := encodeNativeReceipt(nativeReceiptFromPlan(builtinOnly, nil, nil))
	if err != nil {
		t.Fatal(err)
	}
	want := []byte("{\"schema\":\"kiln.native-run.v1\",\"package\":\".\",\"target\":\"app\",\"build_steps\":0,\"test_steps\":1,\"tools\":[],\"outputs\":[]}\n")
	if !bytes.Equal(got, want) {
		t.Fatalf("empty receipt=%s want=%s", got, want)
	}
	plan := NativePlan{Package: "demo", Target: "app", Phases: []NativePlanPhase{{Name: "build"}, {Name: "test", Steps: []NativePlanStep{{Kind: "builtin", Name: "mkdir"}}}}, Outputs: []string{".git/hidden"}}
	if err := validateNativeRunPlan(plan); err == nil || !strings.Contains(err.Error(), ".git") {
		t.Fatalf("reserved output admitted: %v", err)
	}
}

func TestNativeWorkspaceHandoffBuiltinsAndOutputLimits(t *testing.T) {
	l := nativeTestLayout(t)
	input := []byte("frozen input")
	frozen := &frozenNativePlan{
		Source: &frozenNativeSource{bytes: map[string][]byte{"demo/input.txt": input, "demo/tests/test.txt": []byte("test only")}},
		Plan:   NativePlan{Package: "demo", Inputs: []string{"input.txt"}, Phases: []NativePlanPhase{{Name: "build", Inputs: []string{"input.txt"}}, {Name: "test", Inputs: []string{"input.txt", "tests/test.txt"}}}},
	}
	build, test, err := createNativePhaseWorkspaces(l, frozen)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = build.Close(); _ = test.Close() })
	if b, err := build.readRegular("input.txt", 100); err != nil || string(b) != string(input) {
		t.Fatalf("build input=%q err=%v", b, err)
	}
	if st, err := os.Stat(filepath.Join(build.Path, "input.txt")); err != nil || st.Mode().Perm()&0o200 == 0 {
		t.Fatalf("frozen input is not writable in the action workspace: stat=%v err=%v", st, err)
	}
	if _, err := build.readRegular("tests/test.txt", 100); err == nil {
		t.Fatal("test-only input leaked into build")
	}
	if b, err := test.readRegular("tests/test.txt", 100); err != nil || string(b) != "test only" {
		t.Fatalf("test input=%q err=%v", b, err)
	}
	apply := func(name string, args ...string) error {
		return build.ApplyBuiltin(NativePlanStep{Kind: "builtin", Name: name, Argv: args})
	}
	if err := apply("mkdir", "nested"); err != nil {
		t.Fatal(err)
	}
	if err := apply("write", "nested/out.txt", "built"); err != nil {
		t.Fatal(err)
	}
	if err := apply("copy", "nested/out.txt", "copy.txt"); err != nil {
		t.Fatal(err)
	}
	if b, err := build.readRegular("copy.txt", 100); err != nil || string(b) != "built" {
		t.Fatalf("copy=%q err=%v", b, err)
	}
	if err := build.writeNew("missing/child", nil, 0o400, false); err == nil {
		t.Fatal("write created missing parents")
	}
	if err := apply("mkdir", "nested"); err == nil {
		t.Fatal("mkdir overwrote an existing directory")
	}

	boundary := make([]byte, maxNativeOutputBytes)
	if err := build.writeNew("out.bin", boundary, 0o400, false); err != nil {
		t.Fatal(err)
	}
	rows, err := build.collectOutputs([]string{"out.bin"})
	if err != nil || len(rows) != 1 || rows[0].Size != maxNativeOutputBytes {
		t.Fatalf("exact output boundary rows=%v err=%v", rows, err)
	}
	if err := build.writeNew("too-large.bin", append(boundary, 0), 0o400, false); err != nil {
		t.Fatal(err)
	}
	if _, err := build.collectOutputs([]string{"too-large.bin"}); err == nil {
		t.Fatal("per-file output limit plus one accepted")
	}
	if err := syscall.Mkfifo(filepath.Join(build.Path, "fifo-output"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := build.collectOutputs([]string{"fifo-output"}); err == nil {
		t.Fatal("FIFO output was admitted")
	}
	if err := os.Symlink("input.txt", filepath.Join(build.Path, "linked-output")); err != nil {
		t.Fatal(err)
	}
	if _, err := build.collectOutputs([]string{"linked-output"}); err == nil {
		t.Fatal("symlink output was admitted")
	}
	aggregateNames := make([]string, 0, 5)
	for i := 0; i < 4; i++ {
		name := fmt.Sprintf("aggregate-%d", i)
		if err := build.writeNew(name, boundary, 0o400, false); err != nil {
			t.Fatal(err)
		}
		aggregateNames = append(aggregateNames, name)
	}
	aggregate, err := build.collectOutputs(aggregateNames)
	if err != nil || len(aggregate) != 4 {
		t.Fatalf("exact aggregate output boundary rows=%d err=%v", len(aggregate), err)
	}
	if err := build.writeNew("aggregate-extra", []byte("x"), 0o400, false); err != nil {
		t.Fatal(err)
	}
	aggregateNames = append(aggregateNames, "aggregate-extra")
	if _, err := build.collectOutputs(aggregateNames); err == nil {
		t.Fatal("aggregate output limit plus one accepted")
	}
	if err := apply("remove", "copy.txt"); err != nil {
		t.Fatal(err)
	}
	if err := apply("remove", "nested"); err == nil {
		t.Fatal("nonempty directory removed")
	}
	if err := apply("remove", "nested/out.txt"); err != nil {
		t.Fatal(err)
	}
	if err := apply("remove", "nested"); err != nil {
		t.Fatal(err)
	}
	if err := apply("remove", "input.txt"); err != nil {
		t.Fatal(err)
	}
	if err := apply("remove", "input.txt"); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("missing remove err=%v", err)
	}
	if err := build.ApplyBuiltin(NativePlanStep{Kind: "tool", Name: "tool"}); err == nil {
		t.Fatal("tool step was accepted as builtin")
	}

	if err := build.writeNew("artifact", []byte("transfer"), 0o400, false); err != nil {
		t.Fatal(err)
	}
	transferred, err := transferNativeOutputs(build, test, []string{"artifact"})
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(nativeOutputReceiptRows(transferred), []nativeReceiptOutput{{Path: "artifact", Size: 8, SHA256: nativeDigest([]byte("transfer"))}}) {
		t.Fatalf("receipt output=%+v", transferred)
	}
	if b, err := test.readRegular("artifact", 100); err != nil || string(b) != "transfer" {
		t.Fatalf("transferred bytes=%q err=%v", b, err)
	}
	if st, err := os.Stat(filepath.Join(test.Path, "artifact")); err != nil || st.Mode().Perm()&0o200 == 0 {
		t.Fatalf("transferred output is not writable in the test workspace: stat=%v err=%v", st, err)
	}
}

func TestNativeBuiltinRejectedOperationsPreserveWorkspace(t *testing.T) {
	l := nativeTestLayout(t)
	w, err := openNativeWorkspace(l.BuildPath)
	if err != nil {
		t.Fatal(err)
	}
	defer w.Close()

	if err := w.writeNew("source.txt", []byte("source"), 0o600, false); err != nil {
		t.Fatal(err)
	}
	if err := w.writeNew("existing.txt", []byte("keep"), 0o600, false); err != nil {
		t.Fatal(err)
	}
	for name, step := range map[string]NativePlanStep{
		"non-builtin kind":      {Kind: "tool", Name: "copy"},
		"unsupported builtin":   {Kind: "builtin", Name: "execute"},
		"copy arity":            {Kind: "builtin", Name: "copy", Argv: []string{"source.txt"}},
		"mkdir arity":           {Kind: "builtin", Name: "mkdir"},
		"remove arity":          {Kind: "builtin", Name: "remove", Argv: []string{"one", "two"}},
		"invalid write text":    {Kind: "builtin", Name: "write", Argv: []string{"bad.txt", string([]byte{0xff})}},
		"unsafe workspace path": {Kind: "builtin", Name: "mkdir", Argv: []string{"../escape"}},
	} {
		if err := w.ApplyBuiltin(step); err == nil {
			t.Errorf("%s unexpectedly succeeded", name)
		}
	}
	if err := w.copyNew("source.txt", "existing.txt"); err == nil {
		t.Fatal("copy replaced an existing output")
	}
	if err := w.copyNew("missing.txt", "new.txt"); err == nil {
		t.Fatal("copy accepted a missing source")
	}
	if err := w.mkdirNew("existing.txt/child"); err == nil {
		t.Fatal("mkdir traversed a regular file")
	}
	if err := w.writeNew("existing.txt", []byte("replace"), 0o600, false); err == nil {
		t.Fatal("write replaced an existing file")
	}
	if data, err := w.readRegular("existing.txt", 32); err != nil || string(data) != "keep" {
		t.Fatalf("rejected write changed existing bytes to %q (err %v)", data, err)
	}
	if err := syscall.Mkfifo(filepath.Join(w.Path, "fifo"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := w.removeOne("fifo"); err == nil {
		t.Fatal("remove accepted a FIFO")
	}
	if err := os.Symlink("source.txt", filepath.Join(w.Path, "link")); err != nil {
		t.Fatal(err)
	}
	if err := w.removeOne("link"); err == nil {
		t.Fatal("remove accepted a symlink")
	}
}

func TestNativeWorkspaceRejectsReplacedRootAndClosesCleanly(t *testing.T) {
	l := nativeTestLayout(t)
	w, err := openNativeWorkspace(l.BuildPath)
	if err != nil {
		t.Fatal(err)
	}
	moved := l.BuildPath + ".moved"
	if err := os.Rename(l.BuildPath, moved); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(l.BuildPath, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := w.checkStable(); err == nil {
		t.Fatal("replaced workspace root was accepted")
	}
	if err := w.Close(); err != nil {
		t.Fatal(err)
	}
	if err := w.Close(); !errors.Is(err, os.ErrClosed) {
		t.Fatalf("second close error=%v, want os.ErrClosed", err)
	}
}

func TestNativePrivateLayoutAndSealedConfig(t *testing.T) {
	l := nativeTestLayout(t)
	workspace, err := openNativeWorkspace(l.BuildPath)
	if err != nil {
		t.Fatal(err)
	}
	defer workspace.Close()
	runnerBytes := minimalStaticELF()
	runnerPath, runnerIdentity, err := stageNativeExecutable(l.dir("runner"), l.RunnerPath, "kiln", runnerBytes, nativeDigest(runnerBytes), int64(len(runnerBytes)))
	if err != nil {
		t.Fatal(err)
	}
	exe := nativeStagedExecutables{RunnerPath: runnerPath, RunnerSHA256: nativeDigest(runnerBytes), RunnerSize: int64(len(runnerBytes)), RunnerIdentity: runnerIdentity}
	if err := exe.Verify(l); err != nil {
		t.Fatalf("fresh staged paths did not verify: %v", err)
	}
	if _, _, _, _, err := sealNativeStepConfig(l, exe, workspace.Path, "unknown", 0); err == nil {
		t.Fatal("unknown phase was accepted for a sealed configuration")
	}
	cfg, data, digest, configPath, err := sealNativeStepConfig(l, exe, workspace.Path, "build", 0)
	if err != nil {
		t.Fatal(err)
	}
	if digest != nativeDigest(data) || configPath != filepath.Join(l.ControlPath, "build-000.json") {
		t.Fatalf("sealed digest/path mismatch %q %q", digest, configPath)
	}
	if cfg.KilnExe != runnerPath || !reflect.DeepEqual(cfg.RoRoots, []string{l.ToolsPath}) {
		t.Fatalf("unexpected config roots or runner: %+v", cfg)
	}
	if len(cfg.StateRoots) != 0 || len(cfg.Masks) != 0 {
		t.Fatalf("unexpected state or masks: %+v", cfg)
	}
	stored, err := os.ReadFile(configPath)
	if err != nil || !bytes.Equal(stored, data) || nativeDigest(stored) != digest {
		t.Fatalf("readback config bytes differ from sealed bytes: err=%v", err)
	}
	if _, _, _, _, err := sealNativeStepConfig(l, exe, workspace.Path, "build", 0); err == nil {
		t.Fatal("repeated step configuration replaced an existing sealed file")
	}
	parsed, err := sandboxConfigFromBytes(data)
	if err != nil || parsed.KilnExe != runnerPath {
		t.Fatalf("config parse=%+v err=%v", parsed, err)
	}
}

func TestNativeExecutableIdentityIsRetainedForLaterPathUse(t *testing.T) {
	l := nativeTestLayout(t)
	original := minimalStaticELF()
	runnerPath, runnerIdentity, err := stageNativeExecutable(l.dir("runner"), l.RunnerPath, "kiln", original, nativeDigest(original), int64(len(original)))
	if err != nil {
		t.Fatal(err)
	}
	pinPath := filepath.Join(t.TempDir(), "tool")
	if err := os.WriteFile(pinPath, original, 0o500); err != nil {
		t.Fatal(err)
	}
	tools, total, err := stageNativePinnedTools(l, []nativeToolPin{{Name: "tool", SHA256: nativeDigest(original), Path: pinPath}}, int64(len(original)))
	if err != nil {
		t.Fatal(err)
	}
	exe := nativeStagedExecutables{RunnerPath: runnerPath, RunnerSHA256: nativeDigest(original), RunnerSize: int64(len(original)), RunnerIdentity: runnerIdentity, Tools: tools, TotalBytes: total}
	if err := exe.Verify(l); err != nil {
		t.Fatalf("staged executable identities failed: %v", err)
	}
	saved := filepath.Join(l.RunnerPath, "kiln.saved")
	if err := os.Rename(runnerPath, saved); err != nil {
		t.Fatal(err)
	}
	replacement := minimalStaticELF()
	binary.LittleEndian.PutUint64(replacement[24:32], 0x400071)
	if err := os.WriteFile(runnerPath, replacement, 0o500); err != nil {
		t.Fatal(err)
	}
	if err := exe.Verify(l); err == nil || !strings.Contains(err.Error(), "inode changed") {
		t.Fatalf("replacement runner identity error=%v", err)
	}
}

func TestPrepareNativeRunStopsAtSealedPreparation(t *testing.T) {
	root := t.TempDir()
	pkg := filepath.Join(root, "demo")
	if err := os.MkdirAll(pkg, 0o700); err != nil {
		t.Fatal(err)
	}
	build := "kiln 1\napp:\n  inputs: (input.txt)\n  outputs: (out.txt)\n  tools: (fixture)\n  build:\n    fixture build\n  test:\n    fixture test\n"
	if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(pkg, "input.txt"), []byte("frozen"), 0o600); err != nil {
		t.Fatal(err)
	}
	fixture := minimalStaticELF()
	pinned := filepath.Join(t.TempDir(), "fixture")
	if err := os.WriteFile(pinned, fixture, 0o500); err != nil {
		t.Fatal(err)
	}
	userHome, err := nativeUserHome()
	if err != nil {
		t.Fatal(err)
	}
	home, err := os.MkdirTemp(userHome, ".kiln-n2-run-")
	if err != nil {
		t.Fatal(err)
	}
	defer os.RemoveAll(home)
	raw := []string{"fixture=" + nativeDigest(fixture) + "@" + pinned}
	if err := checkNativeStaticELF(readCurrentExecutable(t)); err != nil {
		_, err := prepareNativeRun(root, "demo", home, raw)
		if err == nil || !strings.Contains(err.Error(), "running executable profile") {
			t.Fatalf("unsupported runner was not refused before execution: %v", err)
		}
		return
	}
	run, err := prepareNativeRun(root, "demo", home, raw)
	if err != nil {
		t.Fatal(err)
	}
	defer run.Close()
	if run.Executables.TotalBytes != run.Executables.RunnerSize+int64(len(fixture)) {
		t.Fatalf("executable budget accounting=%d", run.Executables.TotalBytes)
	}
	if len(run.Configs) != 2 {
		t.Fatalf("sealed configs=%d want 2", len(run.Configs))
	}
	for _, cfg := range run.Configs {
		if cfg.SHA256 != nativeDigest(cfg.Bytes) {
			t.Fatal("config hash does not name sealed bytes")
		}
		parsed, err := sandbox.ParseConfig(cfg.Bytes)
		if err != nil || parsed.KilnExe != run.Executables.RunnerPath {
			t.Fatalf("sealed config parse=%v err=%v", parsed, err)
		}
	}
	staged, err := os.ReadFile(filepath.Join(run.Layout.ToolsPath, "fixture"))
	if err != nil || nativeDigest(staged) != nativeDigest(fixture) {
		t.Fatalf("staged pin hash mismatch err=%v", err)
	}
	if b, err := run.Build.readRegular("input.txt", 100); err != nil || string(b) != "frozen" {
		t.Fatalf("build handoff=%q err=%v", b, err)
	}
	if _, err := run.Test.readRegular("input.txt", 100); err != nil {
		t.Fatalf("test shared input missing: %v", err)
	}
	if len(run.Plan.Phases) != 2 {
		t.Fatal("prepared plan lost its phases")
	}
}

func TestPrepareNativeRunRejectsPlanBeforeOpeningToolPin(t *testing.T) {
	root := t.TempDir()
	pkg := filepath.Join(root, "demo")
	if err := os.MkdirAll(pkg, 0o700); err != nil {
		t.Fatal(err)
	}
	build := "kiln 1\napp:\n  tools: (fixture)\n  build:\n    fixture build\n"
	if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build), 0o600); err != nil {
		t.Fatal(err)
	}
	digest := strings.Repeat("a", 64)
	_, err := prepareNativeRun(root, "demo", "", []string{"fixture=" + digest + "@/no/such/tool"})
	if err == nil || !strings.Contains(err.Error(), "test phase") {
		t.Fatalf("error=%v; plan admission did not precede pin opening", err)
	}
	build = "kiln 1\napp:\n  outputs: (.git/hidden)\n  tools: (fixture)\n  build:\n    fixture build\n  test:\n    fixture test\n"
	if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build), 0o600); err != nil {
		t.Fatal(err)
	}
	_, err = prepareNativeRun(root, "demo", "", []string{"fixture=" + digest + "@/no/such/tool"})
	if err == nil || !strings.Contains(err.Error(), ".git") {
		t.Fatalf("unsafe output was not refused before tool staging: %v", err)
	}
}

func sandboxConfigFromBytes(data []byte) (*sandbox.Config, error) { return sandbox.ParseConfig(data) }

func makeNativeRequestBuiltinFixture(t *testing.T, many int) string {
	t.Helper()
	root := t.TempDir()
	pkg := filepath.Join(root, "demo")
	if err := os.Mkdir(pkg, 0o700); err != nil {
		t.Fatal(err)
	}
	var build strings.Builder
	build.WriteString("kiln 1\napp:\n")
	if many > 0 {
		build.WriteString("  inputs: (")
		for i := 0; i < many; i++ {
			fmt.Fprintf(&build, "f%04d ", i)
		}
		build.WriteString(")\n")
		for i := 0; i < many; i++ {
			if err := os.WriteFile(filepath.Join(pkg, fmt.Sprintf("f%04d", i)), nil, 0o600); err != nil {
				t.Fatal(err)
			}
		}
	}
	build.WriteString("  build:\n    mkdir build-marker\n  test:\n    mkdir test-marker\n")
	if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build.String()), 0o600); err != nil {
		t.Fatal(err)
	}
	return root
}

func nativeRequestTestHome(t *testing.T) string {
	t.Helper()
	home, err := nativeUserHome()
	if err != nil {
		t.Fatal(err)
	}
	path, err := os.MkdirTemp(home, ".kiln-request-test-")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(path) })
	return path
}

func requireNativeRequestStaticTestHost(t *testing.T) {
	t.Helper()
	self, err := os.ReadFile("/proc/self/exe")
	if err != nil {
		t.Fatalf("read test executable: %v", err)
	}
	if err := checkNativeStaticELF(self); err != nil {
		if err.Error() == "PT_INTERP is not allowed" {
			t.Skip("KILN15 acceptance requires a CGO_ENABLED=0 test binary; rerun the bounded KILN15 controls with CGO_ENABLED=0")
		}
		t.Fatalf("test executable failed the required static ELF profile: %v", err)
	}
}

func TestPrepareNativeRunWithOptionsDefaultFalseAndSelectedOwner(t *testing.T) {
	requireNativeRequestStaticTestHost(t)
	root := makeNativeRequestBuiltinFixture(t, 0)
	home := nativeRequestTestHome(t)
	legacy, err := prepareNativeRunVersion(root, "demo", home, nil, 2)
	if err != nil {
		t.Fatal(err)
	}
	defer legacy.Close()
	if legacy.RequestAudit || legacy.requestAssertion != nil {
		t.Fatal("legacy wrapper selected request audit")
	}
	selected, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
	if err != nil {
		t.Fatal(err)
	}
	defer selected.Close()
	if selected.requestAssertion == nil || selected.requestAssertion.state != nativeRequestInputsSealed {
		t.Fatal("selected preparation did not seal caller intent")
	}
	t.Run("ordinary input rejected by capture snapshot budget", func(t *testing.T) {
		root := t.TempDir()
		pkg := filepath.Join(root, "demo")
		if err := os.Mkdir(pkg, 0o700); err != nil {
			t.Fatal(err)
		}
		const count = 768
		names := make([]string, count)
		var build strings.Builder
		build.WriteString("kiln 1\napp:\n  inputs: (")
		for i := 0; i < count; i++ {
			name := strings.Repeat("x", 140) + fmt.Sprintf("f%04d", i)
			names[i] = name
			if i > 0 {
				build.WriteByte(' ')
			}
			build.WriteString(name)
			if err := os.WriteFile(filepath.Join(pkg, name), nil, 0o600); err != nil {
				t.Fatal(err)
			}
		}
		build.WriteString(")\n  build:\n    mkdir build-marker\n  test:\n    mkdir test-marker\n")
		if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build.String()), 0o600); err != nil {
			t.Fatal(err)
		}
		home := nativeRequestTestHome(t)
		run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
		var failure *nativeBuildFailure
		var captureFailure *nativecapture.Error
		if run != nil || !errors.As(err, &failure) || failure.Code != "ADMISSION" || failure.Phase != "" || failure.Step != 0 || failure.RunID != "" || failure.Cause.Error() != "native capture rejected: encoding: byte_limit" || !errors.As(failure.Cause, &captureFailure) || captureFailure.Field != "encoding" || captureFailure.Kind != "byte_limit" {
			t.Fatalf("run=%p failure=%+v capture=%+v err=%v", run, failure, captureFailure, err)
		}
		runs := filepath.Join(home, ".local", "share", "kiln", "native-n2", "runs")
		entries, readErr := os.ReadDir(runs)
		if readErr != nil && !os.IsNotExist(readErr) {
			t.Fatal(readErr)
		}
		if len(entries) != 0 {
			t.Fatalf("capture refusal left run entries: %v", entries)
		}
	})
	t.Run("declared tool refused before capture", func(t *testing.T) {
		toolRoot := t.TempDir()
		pkg := filepath.Join(toolRoot, "demo")
		if err := os.Mkdir(pkg, 0o700); err != nil {
			t.Fatal(err)
		}
		build := "kiln 1\napp:\n  tools: fixture\n  build:\n    fixture build\n  test:\n    fixture test\n"
		if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build), 0o600); err != nil {
			t.Fatal(err)
		}
		tool := filepath.Join(t.TempDir(), "fixture")
		image := minimalStaticELF()
		if err := os.WriteFile(tool, image, 0o500); err != nil {
			t.Fatal(err)
		}
		pin := fmt.Sprintf("fixture=%s@%s", nativeDigest(image), tool)
		toolHome := nativeRequestTestHome(t)
		run, err := prepareNativeRunWithOptions(toolRoot, "demo", toolHome, []string{pin}, nativeRunOptions{receiptVersion: 2, requestAudit: true})
		var failure *nativeBuildFailure
		if run != nil || !errors.As(err, &failure) || failure.Code != "ADMISSION" || failure.Phase != "" || failure.Step != 0 || failure.RunID != "" || failure.Cause.Error() != "native request assertion input refused" {
			t.Fatalf("run=%p failure=%+v err=%v", run, failure, err)
		}
		runs := filepath.Join(toolHome, ".local", "share", "kiln", "native-n2", "runs")
		entries, readErr := os.ReadDir(runs)
		if readErr != nil && !os.IsNotExist(readErr) {
			t.Fatal(readErr)
		}
		if len(entries) != 0 {
			t.Fatalf("deferred cleanup left run entries: %v", entries)
		}
	})
}

func TestPrepareNativeRequestAuditRejectsV1BeforeFreeze(t *testing.T) {
	_, err := prepareNativeRunWithOptions(t.TempDir(), "missing", "", nil, nativeRunOptions{receiptVersion: 1, requestAudit: true})
	var failure *nativeBuildFailure
	if !errors.As(err, &failure) || failure.Code != "ADMISSION" || failure.Phase != "" || failure.Step != 0 || failure.RunID != "" || failure.Cause.Error() != "native request audit requires receipt version 2" {
		t.Fatalf("failure=%+v err=%v", failure, err)
	}
}

func TestPrepareNativeRequestAuditUnsupportedVersionPrecedesSelection(t *testing.T) {
	_, err := prepareNativeRunWithOptions(t.TempDir(), "missing", "", nil, nativeRunOptions{receiptVersion: 99, requestAudit: true})
	var failure *nativeBuildFailure
	if !errors.As(err, &failure) || failure.Code != "ADMISSION" || failure.Phase != "" || failure.Step != 0 || failure.RunID != "" || failure.Cause.Error() != "unsupported native receipt version" {
		t.Fatalf("err=%v", err)
	}
}

func TestNativeRequestAssertionInputSealAndRetirement(t *testing.T) {
	requireNativeRequestStaticTestHost(t)
	root := makeNativeRequestBuiltinFixture(t, 0)
	home := nativeRequestTestHome(t)
	run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
	if err != nil {
		t.Fatal(err)
	}
	owner := run.requestAssertion
	if owner == nil || owner.state != nativeRequestInputsSealed || owner.expected.Package != "demo" {
		t.Fatal("caller input assertion was not independently sealed")
	}
	sealed := owner.expected
	sealedBuild := sealed.FrozenBuild
	run.Plan.Package = "mutated-after-seal"
	run.Frozen.Source.bytes["demo/BUILD"][0] ^= 1
	if owner.expected.Package != "demo" || owner.expected.FrozenBuild != sealedBuild || !reflect.DeepEqual(owner.expected, sealed) {
		t.Fatal("owner facts changed with caller Plan/Frozen mutation")
	}
	if err := run.Close(); err != nil {
		t.Fatal(err)
	}
	if run.requestAssertion != nil || owner.state != nativeRequestRetired {
		t.Fatal("Close did not retire and clear run slot")
	}
}

func TestNativeRequestAssertionProductsSealZeroAndOriginalFacts(t *testing.T) {
	requireNativeRequestStaticTestHost(t)
	root := makeNativeRequestBuiltinFixture(t, 0)
	home := nativeRequestTestHome(t)
	run, err := prepareNativeRunWithOptions(root, "demo", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
	if err != nil {
		t.Fatal(err)
	}
	collected, err := transferNativeOutputs(run.Build, run.Test, run.Plan.Outputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := run.Capture.takeProducts(collected, run.Test); err != nil {
		t.Fatal(err)
	}
	if err := run.requestAssertion.sealProducts(collected, run.Test); err != nil {
		t.Fatal(err)
	}
	if run.requestAssertion.state != nativeRequestProductsSealed || len(run.requestAssertion.expected.TestProducts) != 0 {
		t.Fatal("successful zero-output seal not recorded")
	}
	_ = run.Close()

	t.Run("nonzero transfer seal and poison", func(t *testing.T) {
		root := makeNativeBuiltinFixture(t)
		pkg := filepath.Join(root, "pkg")
		build := "kiln 1\napp:\n  inputs: input.txt\n  outputs: artifact.bin\n  build:\n    write artifact.bin \"original\"\n  test:\n    remove artifact.bin\n    write artifact.bin \"mutated-test-copy\"\n"
		if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build), 0o600); err != nil {
			t.Fatal(err)
		}
		home := nativeRequestTestHome(t)
		stage, err := prepareNativeRunWithOptions(root, "pkg", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
		if err != nil {
			t.Fatal(err)
		}
		owner := stage.requestAssertion
		if err := stage.Capture.enterPhase(0, "build"); err != nil {
			t.Fatal(err)
		}
		for i, step := range stage.Plan.Phases[0].Steps {
			argv := append([]string{step.Name}, step.Argv...)
			if err := stage.Capture.checkInvocation("build", i, step, argv, stage.Build.Path, nil); err != nil {
				t.Fatal(err)
			}
			if err := stage.Build.ApplyBuiltin(step); err != nil {
				t.Fatal(err)
			}
		}
		products, err := transferNativeOutputs(stage.Build, stage.Test, stage.Plan.Outputs)
		if err != nil {
			t.Fatal(err)
		}
		if err := stage.Capture.takeProducts(products, stage.Test); err != nil {
			t.Fatal(err)
		}
		if err := owner.sealProducts(products, stage.Test); err != nil {
			t.Fatal(err)
		}
		if owner.state != nativeRequestProductsSealed || len(owner.expected.TestProducts) != 1 {
			t.Fatalf("state=%v products=%+v", owner.state, owner.expected.TestProducts)
		}
		want := owner.expected.TestProducts[0]
		if want.Path != "artifact.bin" || want.Identity.Size != 8 || want.Identity.SHA256 != nativeDigest([]byte("original")) || want.Mode != stage.Test.creationModes["artifact.bin"] {
			t.Fatalf("sealed product=%+v", want)
		}
		copied, err := stage.Test.readRegular("artifact.bin", 64)
		if err != nil || !bytes.Equal(copied, []byte("original")) {
			t.Fatalf("transferred test copy=%q err=%v", copied, err)
		}
		products[0].Bytes[0] = 'X'
		if err := stage.Test.ApplyBuiltin(NativePlanStep{Kind: "builtin", Name: "remove", Argv: []string{"artifact.bin"}}); err != nil {
			t.Fatal(err)
		}
		if err := stage.Test.ApplyBuiltin(NativePlanStep{Kind: "builtin", Name: "write", Argv: []string{"artifact.bin", "changed"}}); err != nil {
			t.Fatal(err)
		}
		changed, err := stage.Test.readRegular("artifact.bin", 64)
		if err != nil || !bytes.Equal(changed, []byte("changed")) {
			t.Fatalf("mutated test copy=%q err=%v", changed, err)
		}
		if owner.expected.TestProducts[0] != want {
			t.Fatal("collected/test-copy mutation changed sealed expected product")
		}
		if err := owner.sealProducts(products, stage.Test); err == nil || owner.state != nativeRequestRetired || len(owner.expected.TestProducts) != 0 {
			t.Fatal("repeat seal did not poison owner")
		}
		if stage.requestAssertion != owner {
			t.Fatal("stage-unit test unexpectedly changed run slot")
		}
		_ = stage.Close()
	})

	t.Run("seal retains only original transferred identity", func(t *testing.T) {
		root := makeNativeBuiltinFixture(t)
		pkg := filepath.Join(root, "pkg")
		build := "kiln 1\napp:\n  inputs: input.txt\n  outputs: artifact.bin\n  build:\n    write artifact.bin \"original\"\n  test:\n    remove artifact.bin\n    write artifact.bin \"mutated-test-copy\"\n"
		if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build), 0o600); err != nil {
			t.Fatal(err)
		}
		home := nativeRequestTestHome(t)
		selected, err := prepareNativeRunWithOptions(root, "pkg", home, nil, nativeRunOptions{receiptVersion: 2, requestAudit: true})
		if err != nil {
			t.Fatal(err)
		}
		owner := selected.requestAssertion
		probe := filepath.Join(selected.Test.Path, "mode-probe")
		if err := selected.Test.writeNew("mode-probe", []byte("probe"), 0o600, false); err != nil {
			t.Fatal(err)
		}
		probeMode, modePresent := selected.Test.creationModes["mode-probe"]
		if !modePresent || probeMode > 4095 {
			t.Fatalf("probe mode=%d present=%v", probeMode, modePresent)
		}
		if err := os.Remove(probe); err != nil {
			t.Fatal(err)
		}
		delete(selected.Test.creationModes, "mode-probe")
		original := []byte("original")
		control := nativeExportControl(t)
		var stdout bytes.Buffer
		sink := &nativeRecordingOutputSink{fn: func(rows []nativeOutputProduct) error {
			if selected.Layout != nil || len(rows) != 1 || rows[0].Name != "artifact.bin" || rows[0].Size != int64(len(original)) || rows[0].SHA256 != nativeDigest(original) {
				t.Fatal("sink metadata differs from original transferred output")
			}
			got, err := io.ReadAll(rows[0].Reader)
			if err != nil || !bytes.Equal(got, original) {
				t.Fatalf("sink bytes=%q err=%v", got, err)
			}
			return nil
		}}
		if err := executePreparedNativeBuild(control, selected, &stdout, sink); err != nil {
			t.Fatal(err)
		}
		if owner.state != nativeRequestConsumed || selected.requestAssertion != nil || sink.calls != 1 {
			t.Fatalf("owner=%v slot=%p sink=%d", owner.state, selected.requestAssertion, sink.calls)
		}
		type product struct {
			Path   string `json:"path"`
			Size   int64  `json:"size"`
			SHA256 string `json:"sha256"`
			Mode   uint32 `json:"mode"`
		}
		var receipt struct {
			Schema  string `json:"schema"`
			Request struct {
				TestProducts []product `json:"test_products"`
			} `json:"request"`
			Phases []struct {
				Phase    string    `json:"phase"`
				Products []product `json:"products"`
			} `json:"phases"`
		}
		if err := json.Unmarshal(stdout.Bytes(), &receipt); err != nil {
			t.Fatal(err)
		}
		want := product{Path: "artifact.bin", Size: int64(len(original)), SHA256: nativeDigest(original), Mode: probeMode}
		if receipt.Schema != "kiln.native-request-audit.v1" || len(receipt.Request.TestProducts) != 1 || receipt.Request.TestProducts[0] != want || len(receipt.Phases) != 2 || receipt.Phases[1].Phase != "test" || len(receipt.Phases[1].Products) != 1 || receipt.Phases[1].Products[0] != want {
			t.Fatalf("receipt original identity/mode mismatch: %+v want=%+v", receipt, want)
		}
	})
}
