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

type toolchainPin struct {
	rootHandle syscall.Handle
	goFile     *os.File
	root       string
	goExe      string
	binding    string
	rootID     fileIdentity
	toolID     fileIdentity
	digest     [32]byte
}

func (pin *toolchainPin) close() {
	if pin == nil {
		return
	}
	if pin.goFile != nil {
		_ = pin.goFile.Close()
	}
	if pin.rootHandle != 0 && pin.rootHandle != syscall.InvalidHandle {
		_ = syscall.CloseHandle(pin.rootHandle)
	}
}

func main() {
	if len(os.Args) != 2 {
		fmt.Fprintln(os.Stderr, "go-tool/launch-binding")
		os.Exit(1)
	}
	if err := run(os.Args[1]); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}

const selectedToolEnv = "BVM_TRUSTED_SETUP_GO"

func run(launchBinding string) error {
	pin, err := verifiedToolchain(launchBinding, true)
	if err != nil {
		return err
	}
	defer pin.close()
	// Keep the root and executable handles open for every child gate so those
	// filesystem objects cannot be replaced after the verification probe.
	env := replaceEnv(os.Environ(), map[string]string{"GOROOT": pin.root, "GOTOOLCHAIN": "local", selectedToolEnv: pin.binding})
	for _, args := range [][]string{{"build", "./..."}, {"vet", "./..."}, {"test", "-v", "-cover", "-count=1", "./..."}, {"test", "-race", "-count=1", "./..."}} {
		cmd := exec.Command(pin.goExe, args...)
		cmd.Env = env
		cmd.Stdout, cmd.Stderr = os.Stdout, os.Stderr
		if err := cmd.Run(); err != nil {
			return fmt.Errorf("Go package gate failed: %s", args[0])
		}
	}
	return nil
}

func verifiedToolchain(binding string, fromTrustedFront bool) (*toolchainPin, error) {
	logicalRoot := runtime.GOROOT()
	physicalRoot, rootID, err := physicalGOROOT(logicalRoot)
	if err != nil {
		return nil, err
	}
	physicalGo, physicalGoID, physicalDigest, err := validatePhysicalTool(physicalRoot)
	if err != nil {
		return nil, err
	}
	pin, err := pinToolchain(physicalRoot, physicalGo, rootID, physicalGoID, physicalDigest)
	if err != nil {
		return nil, err
	}
	verified := false
	defer func() {
		if !verified {
			pin.close()
		}
	}()
	selected, err := exec.LookPath("go")
	if err != nil {
		return nil, stageError("go-tool", "selected-executable")
	}
	selectedAbs, err := filepath.Abs(selected)
	if err != nil {
		return nil, stageError("go-tool", "selected-executable")
	}
	if binding == "" {
		if !selectedExecutableMatchesRoot(logicalRoot, selectedAbs) {
			return nil, stageError("go-tool", "selected-path")
		}
		binding = selectedAbs
	} else if fromTrustedFront {
		absBinding, absErr := filepath.Abs(binding)
		if absErr != nil || !selectedExecutableMatchesRoot(logicalRoot, absBinding) {
			return nil, stageError("go-tool", "selected-path")
		}
		binding = absBinding
	}
	if err := validateSelectedExecutable(logicalRoot, selectedAbs, binding, physicalGo, physicalGoID, physicalDigest); err != nil {
		return nil, err
	}
	version := exec.Command(physicalGo, "version")
	version.Env = replaceEnv(os.Environ(), map[string]string{"GOROOT": physicalRoot, "GOTOOLCHAIN": "local", "GOENV": "off"})
	var output bytes.Buffer
	version.Stdout, version.Stderr = &output, io.Discard
	if err := version.Run(); err != nil || strings.TrimSpace(output.String()) != "go version "+expectedGoVersion+" "+runtime.GOOS+"/"+runtime.GOARCH || runtime.Version() != expectedGoVersion {
		return nil, stageError("go-tool", "version")
	}
	if err := verifyPinnedHandles(pin); err != nil {
		return nil, stageError("go-tool", "changed")
	}
	pin.binding = binding
	if err := verifyPostVersion(logicalRoot, pin); err != nil {
		return nil, err
	}
	verified = true
	return pin, nil
}

func pinToolchain(root, goExe string, expectedRootID, expectedToolID fileIdentity, expectedDigest [32]byte) (*toolchainPin, error) {
	rootHandle, err := openPinnedPath(root, true)
	if err != nil {
		return nil, stageError("go-tool", "root-pin")
	}
	rootID, attrs, err := identityAndAttributes(rootHandle)
	if err != nil || rootID != expectedRootID || attrs&syscall.FILE_ATTRIBUTE_REPARSE_POINT != 0 || attrs&syscall.FILE_ATTRIBUTE_DIRECTORY == 0 {
		syscall.CloseHandle(rootHandle)
		return nil, stageError("go-tool", "root-pin")
	}
	goFile, err := openPinnedFile(goExe)
	if err != nil {
		syscall.CloseHandle(rootHandle)
		return nil, stageError("go-tool", "executable-pin")
	}
	id, digest, err := digestPinnedFile(goFile)
	if err != nil || id != expectedToolID || digest != expectedDigest {
		goFile.Close()
		syscall.CloseHandle(rootHandle)
		return nil, stageError("go-tool", "executable-pin")
	}
	return &toolchainPin{rootHandle: rootHandle, goFile: goFile, root: root, goExe: goExe, rootID: rootID, toolID: id, digest: digest}, nil
}

func openPinnedPath(path string, directory bool) (syscall.Handle, error) {
	name, err := syscall.UTF16PtrFromString(path)
	if err != nil {
		return syscall.InvalidHandle, err
	}
	flags := uint32(syscall.FILE_ATTRIBUTE_NORMAL | 0x00200000) // OPEN_REPARSE_POINT
	access := uint32(0x0080)                                    // FILE_READ_ATTRIBUTES
	if directory {
		flags |= syscall.FILE_FLAG_BACKUP_SEMANTICS
	} else {
		access |= 0x80000000 // GENERIC_READ
	}
	return syscall.CreateFile(name, access, syscall.FILE_SHARE_READ, nil, syscall.OPEN_EXISTING, flags, 0)
}

func openPinnedFile(path string) (*os.File, error) {
	handle, err := openPinnedPath(path, false)
	if err != nil {
		return nil, err
	}
	file := os.NewFile(uintptr(handle), path)
	if file == nil {
		syscall.CloseHandle(handle)
		return nil, fmt.Errorf("cannot wrap pinned executable handle")
	}
	return file, nil
}

func digestPinnedFile(file *os.File) (fileIdentity, [32]byte, error) {
	var zero [32]byte
	handle := syscall.Handle(file.Fd())
	id, attrs, err := identityAndAttributes(handle)
	if err != nil || attrs&syscall.FILE_ATTRIBUTE_REPARSE_POINT != 0 || attrs&syscall.FILE_ATTRIBUTE_DIRECTORY != 0 {
		return fileIdentity{}, zero, fmt.Errorf("pinned executable is not regular")
	}
	if _, err := file.Seek(0, io.SeekStart); err != nil {
		return fileIdentity{}, zero, err
	}
	hasher := sha256.New()
	n, err := io.Copy(hasher, io.LimitReader(file, (128<<20)+1))
	if err != nil || n > 128<<20 {
		return fileIdentity{}, zero, fmt.Errorf("pinned executable exceeds digest bound")
	}
	idAfter, attrsAfter, err := identityAndAttributes(handle)
	if err != nil || idAfter != id || attrsAfter&syscall.FILE_ATTRIBUTE_REPARSE_POINT != 0 || attrsAfter&syscall.FILE_ATTRIBUTE_DIRECTORY != 0 {
		return fileIdentity{}, zero, fmt.Errorf("pinned executable changed")
	}
	if _, err := file.Seek(0, io.SeekStart); err != nil {
		return fileIdentity{}, zero, err
	}
	var sum [32]byte
	copy(sum[:], hasher.Sum(nil))
	return id, sum, nil
}

func verifyPinnedHandles(pin *toolchainPin) error {
	rootID, rootAttrs, err := identityAndAttributes(pin.rootHandle)
	if err != nil || rootID != pin.rootID || rootAttrs&syscall.FILE_ATTRIBUTE_REPARSE_POINT != 0 || rootAttrs&syscall.FILE_ATTRIBUTE_DIRECTORY == 0 {
		return fmt.Errorf("pinned root changed")
	}
	id, digest, err := digestPinnedFile(pin.goFile)
	if err != nil || id != pin.toolID || digest != pin.digest {
		return fmt.Errorf("pinned executable changed")
	}
	return nil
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

func validateSelectedExecutable(logicalRoot, selected, binding, physicalGo string, expectedID fileIdentity, expectedDigest [32]byte) error {
	if binding == "" {
		if !selectedExecutableMatchesRoot(logicalRoot, selected) {
			return stageError("go-tool", "selected-path")
		}
		binding = selected
	}
	if !sameWindowsPath(selected, binding) && !sameWindowsPath(selected, physicalGo) {
		return stageError("go-tool", "selected-binding")
	}
	for _, endpoint := range []string{binding, selected} {
		id, digest, err := fileIdentityAndDigest(endpoint)
		if err != nil || id != expectedID || digest != expectedDigest {
			return stageError("go-tool", "identity")
		}
	}
	return nil
}

func verifyPostVersion(logicalRoot string, pin *toolchainPin) error {
	rootAfter, rootIDAfter, err := physicalGOROOT(logicalRoot)
	if err != nil || !sameWindowsPath(rootAfter, pin.root) || rootIDAfter != pin.rootID {
		return stageError("go-tool", "changed")
	}
	goAfter, idAfter, digestAfter, err := validatePhysicalTool(rootAfter)
	if err != nil || !sameWindowsPath(goAfter, pin.goExe) || idAfter != pin.toolID || digestAfter != pin.digest {
		return stageError("go-tool", "changed")
	}
	selected, err := exec.LookPath("go")
	selectedAbs, absErr := filepath.Abs(selected)
	if err != nil || absErr != nil || validateSelectedExecutable(logicalRoot, selectedAbs, pin.binding, pin.goExe, pin.toolID, pin.digest) != nil {
		return stageError("go-tool", "changed")
	}
	return verifyPinnedHandles(pin)
}

func sameWindowsPath(left, right string) bool {
	return strings.EqualFold(filepath.Clean(left), filepath.Clean(right))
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
