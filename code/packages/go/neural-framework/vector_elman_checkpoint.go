package neuralframework

import (
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"math"
)

const (
	vectorElmanMagic          = "NVELMVEC"
	vectorElmanVersion        = 1
	vectorElmanHeaderBytes    = 24
	maxVectorElmanRecordBytes = vectorElmanHeaderBytes + 8*maxVectorElmanWidth*(maxVectorElmanWidth+2)
	maxVectorElmanEmptyReads  = 100
)

// ErrVectorElmanCheckpoint identifies a malformed, unsupported, or
// incompletely transferred vector Elman record.
var ErrVectorElmanCheckpoint = errors.New("invalid vector Elman checkpoint")

func vectorElmanRecordSize(width int) int {
	return vectorElmanHeaderBytes + 8*width*(width+2)
}

// MarshalBinary returns the canonical, owned V1 checkpoint bytes.
func (model *VectorElman) MarshalBinary() ([]byte, error) {
	if model == nil || model.length == 0 {
		return nil, ErrVectorElmanCheckpoint
	}
	p := model.parameters
	width := len(p.Biases)
	record := make([]byte, vectorElmanRecordSize(width))
	copy(record, vectorElmanMagic)
	record[8] = vectorElmanVersion
	binary.LittleEndian.PutUint16(record[12:], uint16(model.length))
	binary.LittleEndian.PutUint16(record[14:], uint16(width))
	binary.LittleEndian.PutUint64(record[16:], model.step)
	offset := vectorElmanHeaderBytes
	putRow := func(row []float64) {
		for _, value := range row {
			binary.LittleEndian.PutUint64(record[offset:], math.Float64bits(value))
			offset += 8
		}
	}
	putRow(p.InputWeights)
	for _, row := range p.RecurrentWeights {
		putRow(row)
	}
	putRow(p.Biases)
	return record, nil
}

// ParseVectorElmanCheckpoint restores a complete V1 record with no aliases
// to the input bytes. Header fields bound the allocations before decoding.
func ParseVectorElmanCheckpoint(data []byte) (*VectorElman, error) {
	if len(data) < vectorElmanHeaderBytes || len(data) > maxVectorElmanRecordBytes ||
		string(data[:8]) != vectorElmanMagic || data[8] != vectorElmanVersion ||
		data[9] != 0 || data[10] != 0 || data[11] != 0 {
		return nil, ErrVectorElmanCheckpoint
	}
	length := int(binary.LittleEndian.Uint16(data[12:]))
	width := int(binary.LittleEndian.Uint16(data[14:]))
	step := binary.LittleEndian.Uint64(data[16:])
	if !validVectorElmanDimensions(length, width) || step > MaxStep || len(data) != vectorElmanRecordSize(width) {
		return nil, ErrVectorElmanCheckpoint
	}
	p := VectorElmanParameters{make([]float64, width), zeros(width, width), make([]float64, width)}
	offset := vectorElmanHeaderBytes
	getRow := func(row []float64) bool {
		for i := range row {
			value := math.Float64frombits(binary.LittleEndian.Uint64(data[offset:]))
			if !finite(value) {
				return false
			}
			row[i] = value
			offset += 8
		}
		return true
	}
	if !getRow(p.InputWeights) {
		return nil, ErrVectorElmanCheckpoint
	}
	for _, row := range p.RecurrentWeights {
		if !getRow(row) {
			return nil, ErrVectorElmanCheckpoint
		}
	}
	if !getRow(p.Biases) {
		return nil, ErrVectorElmanCheckpoint
	}
	return &VectorElman{length: length, step: step, parameters: p}, nil
}

// ReadVectorElmanCheckpoint consumes a bounded caller-owned stream to EOF.
// The extra byte detects trailing data even on the largest valid record.
func ReadVectorElmanCheckpoint(reader io.Reader) (*VectorElman, error) {
	if reader == nil {
		return nil, ErrVectorElmanCheckpoint
	}
	var data [maxVectorElmanRecordBytes + 1]byte
	var filled, empty int
	for filled < len(data) {
		dest := data[filled:]
		n, err := reader.Read(dest)
		if n < 0 || n > len(dest) {
			return nil, ErrVectorElmanCheckpoint
		}
		filled += n
		if err == io.EOF {
			return ParseVectorElmanCheckpoint(data[:filled])
		}
		if err != nil {
			return nil, fmt.Errorf("%w: %w", ErrVectorElmanCheckpoint, err)
		}
		if n == 0 {
			empty++
			if empty == maxVectorElmanEmptyReads {
				return nil, fmt.Errorf("%w: %w", ErrVectorElmanCheckpoint, io.ErrNoProgress)
			}
		}
	}
	return nil, ErrVectorElmanCheckpoint
}

// TrainStepAndPublish advances one example and calls replace once with the
// owned candidate checkpoint. The caller's synchronous replace must publish
// all bytes on success and preserve its prior checkpoint on error. Update
// the caller's current model only after success. A replace error is returned
// unchanged, with no replacement model or report.
func (model *VectorElman) TrainStepAndPublish(inputs, initial, target []float64, rate float64, replace func([]byte) error) (*VectorElman, VectorElmanGradients, error) {
	if replace == nil {
		return nil, VectorElmanGradients{}, ErrVectorElman
	}
	candidate, report, err := model.TrainStep(inputs, initial, target, rate)
	if err != nil {
		return nil, VectorElmanGradients{}, err
	}
	record, err := candidate.MarshalBinary()
	if err != nil {
		return nil, VectorElmanGradients{}, err
	}
	if err := replace(record); err != nil {
		return nil, VectorElmanGradients{}, err
	}
	return candidate, report, nil
}
