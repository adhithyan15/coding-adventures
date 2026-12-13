//go:build windows

package main

import (
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"strings"
	"syscall"
	"testing"
	"unsafe"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestBoardVMBluetoothWindowsShortAndLongRootSpellingsShareHash(t *testing.T) {
	ownedParent := t.TempDir()
	ownedRoot := filepath.Join(ownedParent, "board-vm-bluetooth-fixture-with-long-name")
	if err := os.Mkdir(ownedRoot, 0o700); err != nil {
		t.Fatalf("create owned long-name fixture root: %v", err)
	}
	shortRoot := windowsPathSpelling(t, getShortPathNameW, ownedRoot)
	longRoot := windowsPathSpelling(t, getLongPathNameW, ownedRoot)
	if strings.EqualFold(filepath.Clean(shortRoot), filepath.Clean(longRoot)) {
		t.Fatalf("Windows filesystem did not provide a distinct 8.3 alias for the owned fixture root: short=%q long=%q", shortRoot, longRoot)
	}
	shortInfo, err := os.Stat(shortRoot)
	if err != nil {
		t.Fatalf("stat short root spelling: %v", err)
	}
	longInfo, err := os.Stat(longRoot)
	if err != nil {
		t.Fatalf("stat long root spelling: %v", err)
	}
	if !os.SameFile(shortInfo, longInfo) {
		t.Fatalf("short and long paths do not identify the same directory: %q, %q", shortRoot, longRoot)
	}
	ensureBoardVMBluetoothFixturePackage(t, longRoot)

	makePackage := func(root string) discovery.Package {
		return discovery.Package{
			Name: "rust/board-vm-bluetooth", Language: "rust",
			Path: filepath.Join(root, "code", "packages", "rust", "board-vm-bluetooth"),
		}
	}
	actualHash := func(pkg discovery.Package, root string, inputs []string, limits map[string]int64, contents map[string][]byte) (string, error) {
		return hasher.HashPackageWithRepositoryInputsBoundedAndMemoryFiles(pkg, root, inputs, limits, contents)
	}
	shortHash, err := hashBoardVMBluetoothWithOptionalRefusals(makePackage(shortRoot), shortRoot, actualHash)
	if err != nil {
		t.Fatalf("hash through actual short path: %v", err)
	}
	longHash, err := hashBoardVMBluetoothWithOptionalRefusals(makePackage(longRoot), longRoot, actualHash)
	if err != nil {
		t.Fatalf("hash through actual long path: %v", err)
	}
	if shortHash != longHash {
		t.Fatalf("same directory produced different package hashes: short=%s long=%s", shortHash, longHash)
	}
}

var (
	kernel32DLL       = syscall.NewLazyDLL("kernel32.dll")
	getShortPathNameW = kernel32DLL.NewProc("GetShortPathNameW")
	getLongPathNameW  = kernel32DLL.NewProc("GetLongPathNameW")
)

const maxWindowsPathBufferUnits = 32768

func windowsPathSpelling(t *testing.T, proc *syscall.LazyProc, path string) string {
	t.Helper()
	source, err := syscall.UTF16FromString(path)
	if err != nil {
		t.Fatalf("encode Windows path for %s: %v", proc.Name, err)
	}
	if len(source) > maxWindowsPathBufferUnits {
		t.Fatalf("input path for %s exceeds the bounded UTF-16 length", proc.Name)
	}
	required, _, callErr := proc.Call(uintptr(unsafe.Pointer(&source[0])), 0, 0)
	if required == 0 {
		t.Fatalf("%s size query failed for %q: %v", proc.Name, path, callErr)
	}
	for attempt := 0; attempt < 3; attempt++ {
		if required >= maxWindowsPathBufferUnits {
			t.Fatalf("%s required buffer exceeds the bounded path length: %d", proc.Name, required)
		}
		destination := make([]uint16, int(required)+1)
		written, _, callErr := proc.Call(
			uintptr(unsafe.Pointer(&source[0])),
			uintptr(unsafe.Pointer(&destination[0])),
			uintptr(len(destination)),
		)
		if written == 0 {
			t.Fatalf("%s failed for %q: %v", proc.Name, path, callErr)
		}
		if written < uintptr(len(destination)) {
			return syscall.UTF16ToString(destination[:written])
		}
		required = written
	}
	t.Fatalf("%s path length kept changing beyond the bounded retry count", proc.Name)
	return ""
}

func TestBoardVMBluetoothWindowsJunctionRootRefusesBeforeHash(t *testing.T) {
	parent := t.TempDir()
	realRoot := filepath.Join(parent, "real-root")
	ensureBoardVMBluetoothFixturePackage(t, realRoot)
	if _, present, _, err := snapshotBoardVMBluetoothOptionalInputs(realRoot); err != nil {
		t.Fatalf("ordinary real root should pass before junction control: %v", err)
	} else if len(present) != 0 {
		t.Fatalf("real-root fixture has unexpected optional inputs: %v", present)
	}
	junction := filepath.Join(parent, "repo-junction")
	output, err := exec.Command("cmd.exe", "/c", "mklink", "/J", junction, realRoot).CombinedOutput()
	if err != nil {
		t.Fatalf("create Windows directory junction: %v\n%s", err, output)
	}
	info, err := os.Lstat(junction)
	if err != nil {
		t.Fatalf("inspect created directory junction: %v", err)
	}
	attributes := reflect.ValueOf(info.Sys())
	if attributes.Kind() == reflect.Pointer {
		if attributes.IsNil() {
			t.Fatal("junction metadata is nil")
		}
		attributes = attributes.Elem()
	}
	if attributes.Kind() != reflect.Struct {
		t.Fatalf("junction metadata has unexpected type %T", info.Sys())
	}
	fileAttributes := attributes.FieldByName("FileAttributes")
	if !fileAttributes.IsValid() || !fileAttributes.CanUint() || fileAttributes.Uint()&0x400 == 0 {
		t.Fatalf("created junction lacks FILE_ATTRIBUTE_REPARSE_POINT: %#v", info.Sys())
	}

	pkg := discovery.Package{
		Name: "rust/board-vm-bluetooth", Language: "rust",
		Path: filepath.Join(junction, "code", "packages", "rust", "board-vm-bluetooth"),
	}
	hashCalled := false
	hash := func(discovery.Package, string, []string, map[string]int64, map[string][]byte) (string, error) {
		hashCalled = true
		return "unexpected", nil
	}
	_, err = hashBoardVMBluetoothWithOptionalRefusals(pkg, junction, hash)
	if err == nil || !strings.Contains(err.Error(), "BLE optional-input root has a symlink ancestor or reparse component") {
		t.Fatalf("repository root junction refusal = %v; want reparse-component refusal", err)
	}
	if hashCalled {
		t.Fatal("package hash callback ran before root junction refusal")
	}
}
