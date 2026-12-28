package hashmap

import "testing"

// replayHashMapBytes maps each byte to one command with a bounded key/value.
// A failing byte string can be replayed directly as a Go fuzz corpus input.
func replayHashMapBytes(t *testing.T, data []byte) {
	t.Helper()
	keys := [][]byte{nil, {}, []byte("a"), {0, 255}, {255}}
	m := New[int]()
	var oracle oracleEntries
	assertHashMapState(t, m, oracle)
	for step, encoded := range data {
		key := keys[int(encoded>>3)%len(keys)]
		value := int(encoded>>5) - 4
		switch encoded & 7 {
		case 0, 1, 2:
			m.Set(key, value)
			oracle.set(key, value)
		case 3:
			if got, want := m.Delete(key), oracle.delete(key); got != want {
				t.Fatalf("step %d input %x: Delete(%x) = %v, want %v", step, data, key, got, want)
			}
		case 4:
			want, present := oracle.get(key)
			if got, ok := m.Get(key); ok != present || (ok && got != want) {
				t.Fatalf("step %d input %x: Get(%x) = (%d,%v), want (%d,%v)", step, data, key, got, ok, want, present)
			}
		case 5:
			m.Clear()
			oracle = nil
		case 6:
			clone := m.Clone()
			cloneOracle := append(oracleEntries(nil), oracle...)
			clone.Set(key, value)
			cloneOracle.set(key, value)
			assertHashMapState(t, clone, cloneOracle)
			clone.Clear()
		case 7:
			for _, item := range m.Keys() {
				if len(item) > 0 {
					item[0] ^= 255
				}
			}
			for _, item := range m.Entries() {
				if len(item.Key) > 0 {
					item.Key[0] ^= 255
				}
			}
		}
		assertHashMapState(t, m, oracle)
	}
}

func FuzzHashMapStateModel(f *testing.F) {
	for _, seed := range [][]byte{nil, {0, 1, 3, 5}, {0xff, 0x87, 0x33, 0x66, 0x77}, {0x20, 0x28, 0x30, 0x38}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 64 {
			return
		}
		replayHashMapBytes(t, data)
	})
}
