//go:build windows

package main

import (
	"bytes"
	"crypto/sha256"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"syscall"
	"unsafe"
)

const expectedGoVersion = "go1.26.1"

var (
	kernel32                 = syscall.NewLazyDLL("kernel32.dll")
	getFinalPathByHandleProc = kernel32.NewProc("GetFinalPathNameByHandleW")
)

type fileIdentity struct {
	volume uint32
	index  uint64
}

func main() {
	if err := run(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}

const selectedToolEnv = "BVM_TRUSTED_SETUP_GO"

func run() error {
	root, goExe, binding, err := verifiedToolchain("")
	if err != nil {
		return err
	}
	// All package commands use the verified physical installation. GOTOOLCHAIN
	// is local so the Go command cannot replace this executable with a download.
	env := replaceEnv(os.Environ(), map[string]string{"GOROOT": root, "GOTOOLCHAIN": "local", selectedToolEnv: binding})
	for _, args := range [][]string{{"build", "./..."}, {"vet", "./..."}, {"test", "-v", "-cover", "-count=1", "./..."}, {"test", "-race", "-count=1", "./..."}} {
		cmd := exec.Command(goExe, args...)
		cmd.Env = env
		cmd.Stdout, cmd.Stderr = os.Stdout, os.Stderr
		if err := cmd.Run(); err != nil {
			return fmt.Errorf("Go package gate failed: %s", args[0])
		}
	}
	return nil
}

func verifiedToolchain(binding string) (string, string, string, error) {
	logicalRoot := runtime.GOROOT()
	physicalRoot, rootID, err := physicalGOROOT(logicalRoot)
	if err != nil {
		return "", "", "", err
	}
	physicalGo, physicalGoID, physicalDigest, err := validatePhysicalTool(physicalRoot)
	if err != nil {
		return "", "", "", err
	}
	selected, err := exec.LookPath("go")
	if err != nil {
		return "", "", "", stageError("go-tool", "selected-executable")
	}
	selectedAbs, err := filepath.Abs(selected)
	if err != nil {
		return "", "", "", stageError("go-tool", "selected-executable")
	}
	if binding == "" {
		if !selectedExecutableMatchesRoot(logicalRoot, selectedAbs) {
			return "", "", "", stageError("go-tool", "selected-path")
		}
		binding = selectedAbs
	} else if !strings.EqualFold(filepath.Clean(selectedAbs), filepath.Clean(binding)) {
		return "", "", "", stageError("go-tool", "selected-binding")
	}
	if err := validateSelectedExecutable(logicalRoot, selectedAbs, binding, physicalGoID, physicalDigest); err != nil {
		return "", "", "", err
	}
	version := exec.Command(physicalGo, "version")
	version.Env = replaceEnv(os.Environ(), map[string]string{"GOROOT": physicalRoot, "GOTOOLCHAIN": "local", "GOENV": "off"})
	var output bytes.Buffer
	version.Stdout, version.Stderr = &output, io.Discard
	if err := version.Run(); err != nil || strings.TrimSpace(output.String()) != "go version "+expectedGoVersion+" windows/amd64" || runtime.Version() != expectedGoVersion {
		return "", "", "", stageError("go-tool", "version")
	}
	rootAfter, rootIDAfter, err := physicalGOROOT(logicalRoot)
	if err != nil || !strings.EqualFold(rootAfter, physicalRoot) || rootIDAfter != rootID {
		return "", "", "", stageError("go-tool", "changed")
	}
	goAfter, idAfter, digestAfter, err := validatePhysicalTool(rootAfter)
	if err != nil || !strings.EqualFold(goAfter, physicalGo) || idAfter != physicalGoID || digestAfter != physicalDigest {
		return "", "", "", stageError("go-tool", "changed")
	}
	selectedIDAfter, selectedDigestAfter, err := fileIdentityAndDigest(binding)
	if err != nil || selectedIDAfter != physicalGoID || selectedDigestAfter != physicalDigest {
		return "", "", "", stageError("go-tool", "changed")
	}
	selectedAfter, err := exec.LookPath("go")
	selectedAfterAbs, absErr := filepath.Abs(selectedAfter)
	if err != nil || absErr != nil || !strings.EqualFold(filepath.Clean(selectedAfterAbs), filepath.Clean(binding)) {
		return "", "", "", stageError("go-tool", "changed")
	}
	return physicalRoot, physicalGo, binding, nil
}

func physicalGOROOT(logicalRoot string) (string, fileIdentity, error) {
	rootHandle, err := openPath(logicalRoot, true, false)
	if err != nil {
		return "", fileIdentity{}, stageError("go-tool", "root-open")
	}
	defer syscall.CloseHandle(rootHandle)
	rootID, err := identity(rootHandle)
	if err != nil {
		return "", fileIdentity{}, stageError("go-tool", "root-identity")
	}
	physicalRoot, err := finalPath(rootHandle)
	if err != nil || !filepath.IsAbs(physicalRoot) || !isDOSRooted(physicalRoot) {
		return "", fileIdentity{}, stageError("go-tool", "root-path")
	}
	physicalRoot = filepath.Clean(physicalRoot)
	physicalHandle, err := openPath(physicalRoot, true, false)
	if err != nil {
		return "", fileIdentity{}, stageError("go-tool", "root-reopen")
	}
	defer syscall.CloseHandle(physicalHandle)
	physicalID, err := identity(physicalHandle)
	if err != nil || physicalID != rootID {
		return "", fileIdentity{}, stageError("go-tool", "root-identity")
	}
	if err := rejectReparseChain(physicalRoot); err != nil {
		return "", fileIdentity{}, stageError("go-tool", "root-reparse")
	}
	return physicalRoot, rootID, nil
}

func validatePhysicalTool(physicalRoot string) (string, fileIdentity, [32]byte, error) {
	var zeroDigest [32]byte
	bin := filepath.Join(physicalRoot, "bin")
	binInfo, err := os.Lstat(bin)
	if err != nil || !binInfo.IsDir() || isReparse(binInfo) {
		return "", fileIdentity{}, zeroDigest, stageError("go-tool", "bin-reparse")
	}
	physicalGo := filepath.Join(bin, "go.exe")
	physicalGoID, physicalDigest, err := fileIdentityAndDigest(physicalGo)
	if err != nil {
		return "", fileIdentity{}, zeroDigest, stageError("go-tool", "physical-executable")
	}
	return physicalGo, physicalGoID, physicalDigest, nil
}

func selectedExecutableMatchesRoot(logicalRoot, selected string) bool {
	return strings.EqualFold(filepath.Clean(selected), filepath.Clean(filepath.Join(logicalRoot, "bin", "go.exe")))
}

func validateSelectedExecutable(logicalRoot, selected, binding string, expectedID fileIdentity, expectedDigest [32]byte) error {
	if binding == "" {
		binding = selected
		if !selectedExecutableMatchesRoot(logicalRoot, selected) {
			return stageError("go-tool", "selected-path")
		}
	} else if !strings.EqualFold(filepath.Clean(selected), filepath.Clean(binding)) {
		return stageError("go-tool", "selected-binding")
	}
	id, digest, err := fileIdentityAndDigest(binding)
	if err != nil || id != expectedID || digest != expectedDigest {
		return stageError("go-tool", "identity")
	}
	return nil
}

func openPath(path string, directory, noFollow bool) (syscall.Handle, error) {
	name, err := syscall.UTF16PtrFromString(path)
	if err != nil {
		return syscall.InvalidHandle, err
	}
	flags := uint32(syscall.FILE_ATTRIBUTE_NORMAL)
	if directory {
		flags = syscall.FILE_FLAG_BACKUP_SEMANTICS
	}
	if noFollow {
		flags |= 0x00200000 // FILE_FLAG_OPEN_REPARSE_POINT
	}
	access := uint32(0x0080)
	if !directory {
		access |= 0x80000000 // GENERIC_READ
	}
	return syscall.CreateFile(name, access, syscall.FILE_SHARE_READ|syscall.FILE_SHARE_WRITE|syscall.FILE_SHARE_DELETE, nil, syscall.OPEN_EXISTING, flags, 0)
}

func identity(handle syscall.Handle) (fileIdentity, error) {
	id, _, err := identityAndAttributes(handle)
	return id, err
}

func finalPath(handle syscall.Handle) (string, error) {
	buf := make([]uint16, 32768)
	n, _, callErr := getFinalPathByHandleProc.Call(uintptr(handle), uintptr(unsafe.Pointer(&buf[0])), uintptr(len(buf)), 0)
	if n == 0 || n >= uintptr(len(buf)) {
		return "", callErr
	}
	path := syscall.UTF16ToString(buf[:n])
	if strings.HasPrefix(path, `\\?\`) {
		path = path[4:]
	}
	return path, nil
}

func isDOSRooted(path string) bool {
	return len(path) >= 3 && ((path[0] >= 'A' && path[0] <= 'Z') || (path[0] >= 'a' && path[0] <= 'z')) && path[1] == ':' && (path[2] == '\\' || path[2] == '/')
}

func rejectReparseChain(path string) error {
	vol := filepath.VolumeName(path)
	if vol == "" {
		return fmt.Errorf("not a DOS path")
	}
	current := vol + string(os.PathSeparator)
	parts := strings.Split(strings.TrimLeft(path[len(current):], `\\/`), string(os.PathSeparator))
	for _, part := range parts {
		if part == "" {
			continue
		}
		current = filepath.Join(current, part)
		info, err := os.Lstat(current)
		if err != nil || isReparse(info) {
			return fmt.Errorf("reparse component")
		}
	}
	return nil
}

func isReparse(info os.FileInfo) bool {
	if info == nil {
		return true
	}
	data, ok := info.Sys().(*syscall.Win32FileAttributeData)
	return !ok || data.FileAttributes&syscall.FILE_ATTRIBUTE_REPARSE_POINT != 0
}

func fileIdentityAndDigest(path string) (fileIdentity, [32]byte, error) {
	var zero [32]byte
	h, err := openPath(path, false, true)
	if err != nil {
		return fileIdentity{}, zero, err
	}
	f := os.NewFile(uintptr(h), path)
	if f == nil {
		syscall.CloseHandle(h)
		return fileIdentity{}, zero, fmt.Errorf("cannot wrap executable handle")
	}
	defer f.Close()
	id, attrs, err := identityAndAttributes(h)
	if err != nil || attrs&syscall.FILE_ATTRIBUTE_REPARSE_POINT != 0 || attrs&syscall.FILE_ATTRIBUTE_DIRECTORY != 0 {
		return fileIdentity{}, zero, fmt.Errorf("executable handle is not a regular non-reparse file")
	}
	digest := sha256.New()
	n, err := io.Copy(digest, io.LimitReader(f, (128<<20)+1))
	if err != nil || n > 128<<20 {
		return fileIdentity{}, zero, fmt.Errorf("executable exceeds bounded digest size")
	}
	idAfter, attrsAfter, err := identityAndAttributes(h)
	if err != nil || idAfter != id || attrsAfter&syscall.FILE_ATTRIBUTE_REPARSE_POINT != 0 || attrsAfter&syscall.FILE_ATTRIBUTE_DIRECTORY != 0 {
		return fileIdentity{}, zero, fmt.Errorf("executable handle changed while hashing")
	}
	var sum [32]byte
	copy(sum[:], digest.Sum(nil))
	return id, sum, nil
}

func identityAndAttributes(handle syscall.Handle) (fileIdentity, uint32, error) {
	var info syscall.ByHandleFileInformation
	if err := syscall.GetFileInformationByHandle(handle, &info); err != nil {
		return fileIdentity{}, 0, err
	}
	return fileIdentity{volume: info.VolumeSerialNumber, index: uint64(info.FileIndexHigh)<<32 | uint64(info.FileIndexLow)}, info.FileAttributes, nil
}

func replaceEnv(environment []string, values map[string]string) []string {
	result := make([]string, 0, len(environment)+len(values))
	for _, entry := range environment {
		key, _, _ := strings.Cut(entry, "=")
		if _, replace := values[strings.ToUpper(key)]; !replace {
			result = append(result, entry)
		}
	}
	for key, value := range values {
		result = append(result, key+"="+value)
	}
	return result
}

func stageError(stage, reason string) error { return fmt.Errorf("%s/%s", stage, reason) }
