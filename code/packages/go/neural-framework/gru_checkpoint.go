package neuralframework

import (
	"encoding/binary"
	"errors"
	"math"
)

const (
	gruCheckpointMagic       = "NGRUVEC0"
	gruCheckpointVersion     = 1
	gruCheckpointHeaderBytes = 16
	gruCheckpointGates       = 3
	gruCheckpointMaxWords    = gruCheckpointGates * gruMaxWidth * (gruMaxWidth + 2)
	gruCheckpointMaxBytes    = gruCheckpointHeaderBytes + 8*gruCheckpointMaxWords
)

// ErrGRUCheckpoint identifies an invalid or unsupported binary checkpoint.
var ErrGRUCheckpoint = errors.New("invalid GRU checkpoint")

// MarshalBinary returns the canonical checkpoint for the architecture and
// parameters. Sequence state is initialized anew by every inference call.
func (m *GRU) MarshalBinary() ([]byte, error) {
	if m == nil || m.width == 0 {
		return nil, ErrGRUCheckpoint
	}
	width := m.width
	wire := make([]byte, gruCheckpointHeaderBytes+8*gruCheckpointGates*width*(width+2))
	copy(wire, gruCheckpointMagic)
	binary.LittleEndian.PutUint16(wire[8:], gruCheckpointVersion)
	binary.LittleEndian.PutUint16(wire[10:], uint16(m.steps))
	binary.LittleEndian.PutUint16(wire[12:], uint16(width))
	offset := gruCheckpointHeaderBytes
	for _, gate := range [...]GRUGate{m.params.Reset, m.params.Update, m.params.Candidate} {
		for _, block := range [...][]float64{gate.Input, gate.Recurrent, gate.Bias} {
			for _, value := range block {
				binary.LittleEndian.PutUint64(wire[offset:], math.Float64bits(value))
				offset += 8
			}
		}
	}
	return wire, nil
}

// ParseGRUCheckpoint accepts one complete V1 record without trailing bytes.
// The header fixes all dimensions before decoding any numeric payload. The
// fixed stack array holds an untrusted record until NewGRU validates and copies
// every parameter, including the exact bit patterns of both signed zeros.
func ParseGRUCheckpoint(data []byte) (*GRU, error) {
	if len(data) < gruCheckpointHeaderBytes || len(data) > gruCheckpointMaxBytes ||
		string(data[:8]) != gruCheckpointMagic ||
		binary.LittleEndian.Uint16(data[8:]) != gruCheckpointVersion ||
		binary.LittleEndian.Uint16(data[14:]) != 0 {
		return nil, ErrGRUCheckpoint
	}
	steps := int(binary.LittleEndian.Uint16(data[10:]))
	width := int(binary.LittleEndian.Uint16(data[12:]))
	if steps < 1 || steps > gruMaxSteps || width < 1 || width > gruMaxWidth {
		return nil, ErrGRUCheckpoint
	}
	gateWords := width * (width + 2)
	words := gruCheckpointGates * gateWords
	if len(data) != gruCheckpointHeaderBytes+8*words {
		return nil, ErrGRUCheckpoint
	}

	var values [gruCheckpointMaxWords]float64
	for i := 0; i < words; i++ {
		offset := gruCheckpointHeaderBytes + 8*i
		values[i] = math.Float64frombits(binary.LittleEndian.Uint64(data[offset:]))
	}
	gate := func(i int) GRUGate {
		v := values[i*gateWords : (i+1)*gateWords]
		return GRUGate{
			Input:     v[:width],
			Recurrent: v[width : gateWords-width],
			Bias:      v[gateWords-width:],
		}
	}
	params := GRUParameters{Reset: gate(0), Update: gate(1), Candidate: gate(2)}
	model, err := NewGRU(steps, params)
	if err != nil {
		return nil, ErrGRUCheckpoint
	}
	return model, nil
}
