// Secure filesystem wrappers.
package capabilitycage

import (
	"os"
	"strings"
)

// checkPath is the gate of every path provider. Browser storage is declared
// under fs but is not a file, so a path provider refuses it even when the
// manifest grants that exact "web-storage:" target.
func checkPath(m *Manifest, action, path string) error {
	if strings.HasPrefix(path, webStoragePrefix) {
		return &CapabilityViolationError{
			Category: CategoryFS,
			Action:   action,
			Target:   path,
			Message:  "a path provider cannot reach browser storage: " + path,
		}
	}
	return m.Check(CategoryFS, action, path)
}

// ReadFile checks fs:read:{path} against m, then reads the named file.
func ReadFile(m *Manifest, path string) ([]byte, error) {
	return StartNew[[]byte]("capability-cage.ReadFile", nil,
		func(op *Operation[[]byte], rf *ResultFactory[[]byte]) *OperationResult[[]byte] {
			op.AddProperty("path", path)
			if err := checkPath(m, ActionRead, path); err != nil {
				return rf.Fail(nil, err)
			}
			data, err := defaultBackend.ReadFile(path)
			if err != nil {
				return rf.Fail(nil, err)
			}
			return rf.Generate(true, false, data)
		}).GetResult()
}

// WriteFile checks fs:write:{path} against m, then writes data to the file.
func WriteFile(m *Manifest, path string, data []byte, perm os.FileMode) error {
	_, err := StartNew[struct{}]("capability-cage.WriteFile", struct{}{},
		func(op *Operation[struct{}], rf *ResultFactory[struct{}]) *OperationResult[struct{}] {
			op.AddProperty("path", path)
			if err := checkPath(m, ActionWrite, path); err != nil {
				return rf.Fail(struct{}{}, err)
			}
			if err := defaultBackend.WriteFile(path, data, perm); err != nil {
				return rf.Fail(struct{}{}, err)
			}
			return rf.Generate(true, false, struct{}{})
		}).GetResult()
	return err
}

// CreateFile checks fs:create:{path} against m, then creates the named file.
func CreateFile(m *Manifest, path string) error {
	_, err := StartNew[struct{}]("capability-cage.CreateFile", struct{}{},
		func(op *Operation[struct{}], rf *ResultFactory[struct{}]) *OperationResult[struct{}] {
			op.AddProperty("path", path)
			if err := checkPath(m, ActionCreate, path); err != nil {
				return rf.Fail(struct{}{}, err)
			}
			if err := defaultBackend.CreateFile(path); err != nil {
				return rf.Fail(struct{}{}, err)
			}
			return rf.Generate(true, false, struct{}{})
		}).GetResult()
	return err
}

// DeleteFile checks fs:delete:{path} against m, then removes the named file.
func DeleteFile(m *Manifest, path string) error {
	_, err := StartNew[struct{}]("capability-cage.DeleteFile", struct{}{},
		func(op *Operation[struct{}], rf *ResultFactory[struct{}]) *OperationResult[struct{}] {
			op.AddProperty("path", path)
			if err := checkPath(m, ActionDelete, path); err != nil {
				return rf.Fail(struct{}{}, err)
			}
			if err := defaultBackend.DeleteFile(path); err != nil {
				return rf.Fail(struct{}{}, err)
			}
			return rf.Generate(true, false, struct{}{})
		}).GetResult()
	return err
}

// ListDir checks fs:list:{path} against m, then returns directory entries.
func ListDir(m *Manifest, path string) ([]string, error) {
	return StartNew[[]string]("capability-cage.ListDir", nil,
		func(op *Operation[[]string], rf *ResultFactory[[]string]) *OperationResult[[]string] {
			op.AddProperty("path", path)
			if err := checkPath(m, ActionList, path); err != nil {
				return rf.Fail(nil, err)
			}
			names, err := defaultBackend.ListDir(path)
			if err != nil {
				return rf.Fail(nil, err)
			}
			return rf.Generate(true, false, names)
		}).GetResult()
}
