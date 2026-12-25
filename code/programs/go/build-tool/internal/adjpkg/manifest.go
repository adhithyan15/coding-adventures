// Package adjpkg holds what the build tool knows about ADJ rulebook packages
// (code/specs/ADJ-PACKAGES.md): how to read the two manifest fields it acts
// on, and where a manifest is allowed to live.
//
// Every question here fails closed. An ADJ package that the tool silently
// ignores is a rulebook that is never tested, and the build still says it
// passed. So anything this package cannot understand is an error.
package adjpkg

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"os"
	"path/filepath"
	"strconv"
	"strings"
)

// ManifestName is the file that makes a directory an ADJ package.
const ManifestName = "adj-package.json"

// maxManifestBytes bounds one manifest. A manifest lists file names; a
// megabyte is thousands of them.
const maxManifestBytes = 1 << 20

// Manifest is the part of adj-package.json the build tool reads. adj-pack
// validates the rest of the schema inside the package's own BUILD.
type Manifest struct {
	Files        []string // every file in the package, slash-separated
	Dependencies []string // package names such as "facts/mathematics"
}

// ReadManifest reads dir/adj-package.json. present is false, with no error,
// when the directory has no manifest at all.
func ReadManifest(dir string) (manifest Manifest, present bool, err error) {
	path := filepath.Join(dir, ManifestName)
	info, err := os.Lstat(path)
	if os.IsNotExist(err) {
		return Manifest{}, false, nil
	}
	if err != nil {
		return Manifest{}, false, errors.New(ManifestName + " cannot be inspected")
	}
	// A link or a device is refused before it is opened.
	if !info.Mode().IsRegular() {
		return Manifest{}, true, errors.New(ManifestName + " is not a regular file")
	}
	file, err := os.Open(path)
	if err != nil {
		return Manifest{}, true, errors.New(ManifestName + " cannot be read")
	}
	defer file.Close()
	data, err := io.ReadAll(io.LimitReader(file, maxManifestBytes+1))
	if err != nil || len(data) > maxManifestBytes {
		return Manifest{}, true, errors.New(ManifestName + " cannot be read within " + strconv.Itoa(maxManifestBytes) + " bytes")
	}
	manifest, err = parseManifest(data)
	return manifest, true, err
}

func parseManifest(data []byte) (Manifest, error) {
	var manifest Manifest
	fields, err := object(data)
	if err != nil {
		return manifest, errors.New(ManifestName + ": " + err.Error())
	}
	if raw, ok := fields["files"]; ok {
		if err := json.Unmarshal(raw, &manifest.Files); err != nil {
			return manifest, errors.New(ManifestName + ": files is not a list of strings")
		}
		for _, name := range manifest.Files {
			if !safeRelativePath(name) {
				return manifest, errors.New(ManifestName + ": files entry " + strconv.Quote(name) + " is not a relative path inside the package")
			}
		}
	}
	if raw, ok := fields["dependencies"]; ok {
		dependencies, err := object(raw)
		if err != nil {
			return manifest, errors.New(ManifestName + ": dependencies: " + err.Error())
		}
		for name := range dependencies {
			manifest.Dependencies = append(manifest.Dependencies, name)
		}
	}
	return manifest, nil
}

// object decodes one JSON object and refuses a repeated key. encoding/json
// keeps the last of two "dependencies" members without a word, which would
// let the first one vanish.
func object(data []byte) (map[string]json.RawMessage, error) {
	decoder := json.NewDecoder(bytes.NewReader(data))
	if token, err := decoder.Token(); err != nil || token != json.Delim('{') {
		return nil, errors.New("not a JSON object")
	}
	fields := make(map[string]json.RawMessage)
	for decoder.More() {
		token, err := decoder.Token()
		key, isString := token.(string)
		if err != nil || !isString {
			return nil, errors.New("malformed JSON")
		}
		if _, repeated := fields[key]; repeated {
			return nil, errors.New("duplicate key " + strconv.Quote(key))
		}
		var value json.RawMessage
		if err := decoder.Decode(&value); err != nil {
			return nil, errors.New("malformed JSON")
		}
		fields[key] = value
	}
	if token, err := decoder.Token(); err != nil || token != json.Delim('}') {
		return nil, errors.New("malformed JSON")
	}
	if _, err := decoder.Token(); err != io.EOF {
		return nil, errors.New("data after the JSON object")
	}
	return fields, nil
}

// safeRelativePath accepts "a.adj" and "tests/a.json"; it refuses anything
// that could name a file outside the package on any supported system.
func safeRelativePath(name string) bool {
	if name == "" || strings.ContainsAny(name, "\\:\x00") {
		return false
	}
	for _, segment := range strings.Split(name, "/") {
		if segment == "" || segment == "." || segment == ".." {
			return false
		}
	}
	return true
}
