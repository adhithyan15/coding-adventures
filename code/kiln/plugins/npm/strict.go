package npm

// The one reader for every configuration and manifest the pack reads.
//
// The package manager and the compiler honour a key only when it is spelled
// exactly.  Go's struct decoding matches keys whatever their case, so
// {"include":["src"],"Include":[]} would show the pack an empty list while the
// compiler globs.  Here a document is read as plain maps: keys are looked up
// exactly, a key repeated in one object is refused, and so is a key that
// differs from a known one only in case.

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

type object = map[string]any

const maxDepth = 32

func strictValue(d *json.Decoder, depth int) (any, error) {
	if depth > maxDepth {
		return nil, errors.New("JSON nests too deeply")
	}
	t, err := d.Token()
	if err != nil {
		return nil, err
	}
	switch t {
	case json.Delim('['):
		list := []any{}
		for d.More() {
			v, err := strictValue(d, depth+1)
			if err != nil {
				return nil, err
			}
			list = append(list, v)
		}
		_, err := d.Token()
		return list, err
	case json.Delim('{'):
		out := object{}
		for d.More() {
			k, err := d.Token()
			if err != nil {
				return nil, err
			}
			key, ok := k.(string)
			if !ok {
				return nil, errors.New("an object key is not a string")
			}
			if _, dup := out[key]; dup {
				return nil, errors.New("the key " + clip(key) + " appears twice")
			}
			if out[key], err = strictValue(d, depth+1); err != nil {
				return nil, err
			}
		}
		_, err := d.Token()
		return out, err
	}
	return t, nil
}

// readObject reads a file holding one JSON object.
func readObject(read kp.Reader, name string) (object, error) {
	data, err := read.ReadFile(name)
	if err != nil {
		return nil, err
	}
	d := json.NewDecoder(bytes.NewReader(data))
	d.UseNumber()
	v, err := strictValue(d, 0)
	if err == nil {
		if _, more := d.Token(); more != io.EOF {
			err = errors.New("data after the document")
		}
	}
	o, ok := v.(object)
	if err == nil && !ok {
		err = errors.New("not an object")
	}
	if err != nil {
		return nil, errors.New(name + " is not plain JSON: " + err.Error())
	}
	return o, nil
}

// exactKeys refuses a key that is a known one in another case.
func exactKeys(o object, known ...string) error {
	for _, key := range sortedKeys(o) {
		for _, k := range known {
			if key != k && strings.EqualFold(key, k) {
				return errors.New("the key " + clip(key) + " must be spelled " + k)
			}
		}
	}
	return nil
}

// onlyKeys refuses every key that is not listed.
func onlyKeys(o object, known ...string) error {
	for _, key := range sortedKeys(o) {
		if !contains(known, key) {
			return errors.New("the key " + clip(key) + " is not one the pack understands")
		}
	}
	return nil
}

// stringMap reads an optional object of strings.
func stringMap(o object, key string) (map[string]string, error) {
	out := map[string]string{}
	v, present := o[key]
	if !present {
		return out, nil
	}
	m, ok := v.(object)
	if !ok {
		return nil, errors.New(key + " is not an object")
	}
	for k, x := range m {
		s, ok := x.(string)
		if !ok {
			return nil, errors.New(key + " holds something that is not a string")
		}
		out[k] = s
	}
	return out, nil
}

// stringList reads an optional list of strings.
func stringList(o object, key string) ([]string, error) {
	v, present := o[key]
	if !present {
		return nil, nil
	}
	list, ok := v.([]any)
	if !ok {
		return nil, errors.New(key + " is not a list")
	}
	var out []string
	for _, x := range list {
		s, ok := x.(string)
		if !ok {
			return nil, errors.New(key + " holds something that is not a string")
		}
		out = append(out, s)
	}
	return out, nil
}
