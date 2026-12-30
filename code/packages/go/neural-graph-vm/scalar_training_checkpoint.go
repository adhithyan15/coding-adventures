package neuralgraphvm

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math"
)

const (
	scalarSnapshotMagic     = "NN58GO1\x00"
	scalarSnapshotHeaderLen = 69 // magic, identity, three floats, cursor, and ID length
)

// SerializeScalarTrainingState emits a fresh data-only Go checkpoint at a
// boundary with two zero gradient buffers.
func SerializeScalarTrainingState(module ScalarTrainingModule, state ScalarTrainingState) ([]byte, error) {
	if !module.matches(state) || state.gradients != (ScalarParameterValues{}) {
		return nil, errors.New("scalar training checkpoint requires valid state with zero gradients")
	}
	data := make([]byte, 0, scalarSnapshotHeaderLen+len(state.sequence))
	data = append(data, scalarSnapshotMagic...)
	data = append(data, state.identity[:]...)
	data = binary.BigEndian.AppendUint64(data, math.Float64bits(state.rate))
	data = binary.BigEndian.AppendUint64(data, math.Float64bits(state.parameters.Weight))
	data = binary.BigEndian.AppendUint64(data, math.Float64bits(state.parameters.Bias))
	data = binary.BigEndian.AppendUint32(data, state.index)
	data = append(data, byte(len(state.sequence)))
	return append(data, state.sequence...), nil
}

// RestoreScalarTrainingState validates and copies a Go checkpoint. The input
// byte slice has no connection to the returned value.
func RestoreScalarTrainingState(module ScalarTrainingModule, data []byte) (ScalarTrainingState, error) {
	if module.code == nil || len(data) <= scalarSnapshotHeaderLen || len(data) > scalarSnapshotHeaderLen+64 {
		return ScalarTrainingState{}, errors.New("invalid scalar training checkpoint size or module")
	}
	if string(data[:8]) != scalarSnapshotMagic || !bytes.Equal(data[8:40], module.identity[:]) {
		return ScalarTrainingState{}, errors.New("incorrect scalar training checkpoint format or model")
	}
	if int(data[68]) != len(data)-scalarSnapshotHeaderLen {
		return ScalarTrainingState{}, errors.New("incorrect scalar training checkpoint sequence length")
	}
	rate := math.Float64frombits(binary.BigEndian.Uint64(data[40:48]))
	weight := math.Float64frombits(binary.BigEndian.Uint64(data[48:56]))
	bias := math.Float64frombits(binary.BigEndian.Uint64(data[56:64]))
	index := binary.BigEndian.Uint32(data[64:68])
	sequence := string(data[scalarSnapshotHeaderLen:])
	if !scalarFinite(rate) || rate <= 0 || !scalarFinite(weight) || !scalarFinite(bias) || index > scalarTerminalIndex || !scalarASCII(sequence) {
		return ScalarTrainingState{}, errors.New("invalid scalar training checkpoint values")
	}
	return ScalarTrainingState{
		identity: module.identity, rate: rate, index: index, sequence: sequence,
		parameters: ScalarParameterValues{Weight: weight, Bias: bias},
	}, nil
}
