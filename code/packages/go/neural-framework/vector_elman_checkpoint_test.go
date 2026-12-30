package neuralframework_test

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"io"
	"math"
	"os"
	"path/filepath"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

// Independently authored V1 fields: T=3, H=2, step=7, W=[-0, 2^-1074],
// R=[[1,-2],[.5,-.25]], b=[3,-4]. Each concatenated word is little-endian.
const elmanGoldenHex = "4e56454c4d56454301000000030002000700000000000000" +
	"00000000000000800100000000000000" +
	"000000000000f03f00000000000000c0000000000000e03f000000000000d0bf" +
	"000000000000084000000000000010c0"

func elmanGolden(t testing.TB) []byte {
	t.Helper()
	data, err := hex.DecodeString(elmanGoldenHex)
	if err != nil {
		t.Fatal(err)
	}
	return data
}

func TestVectorElmanWireGolden(t *testing.T) {
	data := elmanGolden(t)
	model, err := nn.ParseVectorElmanCheckpoint(data)
	if err != nil || model.Step() != 7 {
		t.Fatalf("wire restore: model=%v err=%v", model, err)
	}
	p := model.Parameters()
	if math.Float64bits(p.InputWeights[0]) != 1<<63 || math.Float64bits(p.InputWeights[1]) != 1 ||
		p.RecurrentWeights[0][0] != 1 || p.RecurrentWeights[0][1] != -2 ||
		p.RecurrentWeights[1][0] != .5 || p.RecurrentWeights[1][1] != -.25 ||
		p.Biases[0] != 3 || p.Biases[1] != -4 {
		t.Fatalf("decoded values: %+v", p)
	}
	encoded, err := model.MarshalBinary()
	if err != nil || !bytes.Equal(encoded, data) {
		t.Fatalf("wire encode: %x, %v", encoded, err)
	}
	data[0], encoded[1] = 0, 0
	repeated, err := model.MarshalBinary()
	if err != nil || !bytes.Equal(repeated, elmanGolden(t)) {
		t.Fatalf("checkpoint bytes alias model: %x, %v", repeated, err)
	}
}

func TestVectorElmanWireRejectsMalformedRecords(t *testing.T) {
	golden := elmanGolden(t)
	for n := range golden {
		if model, err := nn.ParseVectorElmanCheckpoint(golden[:n]); model != nil || !errors.Is(err, nn.ErrVectorElmanCheckpoint) {
			t.Fatalf("prefix length %d accepted: %v", n, err)
		}
	}
	tests := map[string]func([]byte) []byte{
		"unknown magic":   func(data []byte) []byte { data[0] ^= 1; return data },
		"unknown version": func(data []byte) []byte { data[8] = 2; return data },
		"zero length":     func(data []byte) []byte { data[12] = 0; return data },
		"large length":    func(data []byte) []byte { data[12] = 65; return data },
		"zero width":      func(data []byte) []byte { data[14] = 0; return data },
		"large width":     func(data []byte) []byte { data[14] = 17; return data },
		"width mismatch":  func(data []byte) []byte { data[14] = 3; return data },
		"trailing":        func(data []byte) []byte { return append(data, 0) },
		"oversize":        func(data []byte) []byte { return make([]byte, 2329) },
		"counter": func(data []byte) []byte {
			binary.LittleEndian.PutUint64(data[16:], nn.MaxStep+1)
			return data
		},
		"nan input": func(data []byte) []byte {
			binary.LittleEndian.PutUint64(data[24:], math.Float64bits(math.NaN()))
			return data
		},
		"infinite recurrent": func(data []byte) []byte {
			binary.LittleEndian.PutUint64(data[48:], math.Float64bits(math.Inf(1)))
			return data
		},
		"infinite bias": func(data []byte) []byte {
			binary.LittleEndian.PutUint64(data[80:], math.Float64bits(math.Inf(-1)))
			return data
		},
	}
	for name, mutate := range tests {
		t.Run(name, func(t *testing.T) {
			model, err := nn.ParseVectorElmanCheckpoint(mutate(elmanGolden(t)))
			if model != nil || !errors.Is(err, nn.ErrVectorElmanCheckpoint) {
				t.Fatalf("invalid record accepted: %v", err)
			}
		})
	}
	for offset := 9; offset <= 11; offset++ {
		record := elmanGolden(t)
		record[offset] = 0x80
		if model, err := nn.ParseVectorElmanCheckpoint(record); model != nil || !errors.Is(err, nn.ErrVectorElmanCheckpoint) {
			t.Fatalf("reserved offset %d accepted: %v", offset, err)
		}
	}
	for _, invalid := range []*nn.VectorElman{nil, {}} {
		if data, err := invalid.MarshalBinary(); data != nil || !errors.Is(err, nn.ErrVectorElmanCheckpoint) {
			t.Fatalf("invalid model encoded: %x, %v", data, err)
		}
	}
	binary.LittleEndian.PutUint64(golden[16:], nn.MaxStep)
	exhausted, err := nn.ParseVectorElmanCheckpoint(golden)
	if err != nil {
		t.Fatal(err)
	}
	inputs, initial, target := []float64{0.5, -0.7, 0.6}, []float64{0, 0}, []float64{0.3, -0.8}
	if _, err := exhausted.Gradients(inputs, initial, target); err != nil {
		t.Fatal(err)
	}
	next, trace, err := exhausted.TrainStep(inputs, initial, target, 0.1)
	requireElmanRefusal(t, next, trace, err, nn.ErrVectorElman)
	if !bytes.Equal(golden, elmanMarshal(t, exhausted)) {
		t.Fatal("an exhausted step rolled the wire counter")
	}
}

type elmanTestReader func([]byte) (int, error)

func (f elmanTestReader) Read(data []byte) (int, error) { return f(data) }

func TestVectorElmanBoundedReadFaultsAndRetry(t *testing.T) {
	record := elmanGolden(t)
	reader := bytes.NewReader(record)
	short := func(data []byte) (int, error) {
		n, err := reader.Read(data[:1])
		if reader.Len() == 0 {
			return n, io.EOF
		}
		return n, err
	}
	model, err := nn.ReadVectorElmanCheckpoint(elmanTestReader(short))
	if err != nil || !bytes.Equal(elmanMarshal(t, model), record) {
		t.Fatalf("short reads with final EOF: %v", err)
	}
	max, err := nn.NewVectorElman(64, elmanParameters(16, func() float64 { return 0 }))
	if err != nil {
		t.Fatal(err)
	}
	maxRecord := elmanMarshal(t, max)
	if len(maxRecord) != 2328 {
		t.Fatalf("maximum record bytes=%d", len(maxRecord))
	}
	if accepted, err := nn.ReadVectorElmanCheckpoint(bytes.NewReader(maxRecord)); err != nil || accepted.Step() != 0 {
		t.Fatalf("maximum record rejected: %v", err)
	}
	prior := elmanMarshal(t, model)
	transport := errors.New("injected read failure")
	var consumed, calls int
	for _, fault := range []struct {
		reader     io.Reader
		underlying error
	}{
		{nil, nil},
		{bytes.NewReader(record[:len(record)-1]), nil},
		{elmanTestReader(func(data []byte) (int, error) { return copy(data, record[:9]), transport }), transport},
		{elmanTestReader(func(data []byte) (int, error) { return copy(data, record), transport }), transport},
		{elmanTestReader(func(data []byte) (int, error) { return -1, io.EOF }), nil},
		{elmanTestReader(func(data []byte) (int, error) { return len(data) + 1, nil }), nil},
		{elmanTestReader(func([]byte) (int, error) { calls++; return 0, nil }), io.ErrNoProgress},
		{elmanTestReader(func(data []byte) (int, error) { consumed += len(data); return len(data), nil }), nil},
	} {
		replacement, err := nn.ReadVectorElmanCheckpoint(fault.reader)
		if replacement != nil || !errors.Is(err, nn.ErrVectorElmanCheckpoint) ||
			(fault.underlying != nil && !errors.Is(err, fault.underlying)) {
			t.Fatalf("fault incorrectly accepted or classified: %v", err)
		}
		if !bytes.Equal(elmanMarshal(t, model), prior) {
			t.Fatal("transfer fault changed retained runner state")
		}
	}
	if consumed != 2329 || calls != 100 {
		t.Fatalf("reader bounds: consumed %d bytes, %d empty reads", consumed, calls)
	}
	if replacement, err := nn.ReadVectorElmanCheckpoint(bytes.NewReader(append(maxRecord, 0))); replacement != nil ||
		!errors.Is(err, nn.ErrVectorElmanCheckpoint) {
		t.Fatalf("oversized stream accepted: %v", err)
	}
	retried, err := nn.ReadVectorElmanCheckpoint(bytes.NewReader(record))
	if err != nil || !bytes.Equal(elmanMarshal(t, retried), prior) {
		t.Fatalf("clean retry failed: %v", err)
	}
}

func TestVectorElmanPublicationFaultsPreservePriorFileAndModel(t *testing.T) {
	model, err := nn.ParseVectorElmanCheckpoint(elmanGolden(t))
	if err != nil {
		t.Fatal(err)
	}
	old := elmanMarshal(t, model)
	dir := t.TempDir()
	path := filepath.Join(dir, "elman.bin")
	stage := filepath.Join(dir, "staged.bin")
	if err := os.WriteFile(path, old, 0600); err != nil {
		t.Fatal(err)
	}
	inputs, initial, target := []float64{0.5, -0.7, 0.6}, []float64{0, 0}, []float64{0.3, -0.8}
	uninterrupted, _, err := model.TrainStep(inputs, initial, target, 0.1)
	if err != nil {
		t.Fatal(err)
	}
	want := elmanMarshal(t, uninterrupted)
	writeFault, replaceFault := errors.New("injected staged write fault"), errors.New("injected replacement fault")
	for _, failure := range []error{writeFault, replaceFault, nil} {
		var attempts int
		replacement, trace, err := model.TrainStepAndPublish(inputs, initial, target, 0.1, func(data []byte) error {
			attempts++
			if !bytes.Equal(data, want) {
				t.Fatalf("retry differed from uninterrupted bytes: %x", data)
			}
			if failure == writeFault {
				if err := os.WriteFile(stage, data[:17], 0600); err != nil {
					t.Fatal(err)
				}
				return writeFault
			}
			if err := os.WriteFile(stage, data, 0600); err != nil {
				return err
			}
			if failure == replaceFault {
				return replaceFault
			}
			if err := os.Rename(stage, path); err != nil {
				return err
			}
			data[0] ^= 0xff // Publication snapshot is now owned by the callback.
			return nil
		})
		if attempts != 1 || !bytes.Equal(elmanMarshal(t, model), old) {
			t.Fatal("publication changed the old model or repeated the callback")
		}
		file, fileErr := os.ReadFile(path)
		if fileErr != nil {
			t.Fatal(fileErr)
		}
		if failure != nil {
			requireElmanRefusal(t, replacement, trace, err, failure)
			if !bytes.Equal(file, old) {
				t.Fatal("prior committed file changed on injected failure")
			}
		} else if err != nil || !bytes.Equal(file, want) || !bytes.Equal(elmanMarshal(t, replacement), want) {
			t.Fatalf("publication retry did not replace exact bytes: %v", err)
		}
	}
	replacement, trace, err := model.TrainStepAndPublish(inputs, initial, target, 0.1, nil)
	requireElmanRefusal(t, replacement, trace, err, nn.ErrVectorElman)
	replacement, trace, err = model.TrainStepAndPublish(inputs, initial, target, 0, func([]byte) error {
		t.Fatal("invalid update reached publication")
		return nil
	})
	requireElmanRefusal(t, replacement, trace, err, nn.ErrVectorElman)
}
