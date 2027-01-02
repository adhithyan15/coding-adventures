package fixture

import raw "bytes"

func build(seed func() string) *raw.Buffer {
	return (
		raw.NewBufferString(seed()))
}

func length(seed func() string) int {
	buffer := build(seed)
	return buffer.Len()
}
