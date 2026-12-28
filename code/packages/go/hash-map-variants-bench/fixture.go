// Package hashmapvariantsbench contains a reproducible consumer benchmark for
// the three Go hash-map implementations in this repository.
package hashmapvariantsbench

import "encoding/binary"

const fixtureSeed uint64 = 0xC0FFEE

type fixture struct {
	keys   [][]byte
	misses [][]byte
}

// newFixture computes distinct binary keys before any benchmark timer starts.
// Prefix domains 0 and 1 keep present and missing keys disjoint.
func newFixture(n int) fixture {
	f := fixture{keys: make([][]byte, n), misses: make([][]byte, n)}
	state := fixtureSeed
	for i := 0; i < n; i++ {
		f.keys[i] = make([]byte, 16)
		f.misses[i] = make([]byte, 16)
		binary.BigEndian.PutUint32(f.keys[i], uint32(i))
		binary.BigEndian.PutUint32(f.misses[i], uint32(i+n))
		for _, key := range [][]byte{f.keys[i], f.misses[i]} {
			for offset := 4; offset < len(key); offset += 8 {
				state ^= state >> 12
				state ^= state << 25
				state ^= state >> 27
				word := state * 2685821657736338717
				for j := offset; j < offset+8 && j < len(key); j++ {
					key[j] = byte(word)
					word >>= 8
				}
			}
		}
	}
	return f
}
