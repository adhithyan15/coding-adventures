package dspconv

import "testing"

type splitMix64 struct {
	state uint64
}

func newSplitMix64(seed uint64) *splitMix64 {
	return &splitMix64{state: seed}
}

func (r *splitMix64) nextU64() uint64 {
	r.state += 0x9e3779b97f4a7c15
	z := r.state
	z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9
	z = (z ^ (z >> 27)) * 0x94d049bb133111eb
	return z ^ (z >> 31)
}

func (r *splitMix64) bounded(limit uint64) uint64 {
	if limit == 0 {
		return 0
	}
	return r.nextU64() % limit
}

func (r *splitMix64) sampleF32() float32 {
	u := r.nextU64()
	mantissa := float32(u&0x00ffffff) / float32(0x01000000)
	return mantissa*2.0 - 1.0
}

var allModes = [4]BoundaryMode{
	BoundaryZero,
	BoundaryReplicate,
	BoundaryReflect,
	BoundaryWrap,
}

func TestPBTConv1DLinearityAndIdentity(t *testing.T) {
	rng := newSplitMix64(0xD504_1111_2222_3333)
	for iter := 0; iter < 80; iter++ {
		n := 1 + int(rng.bounded(64))
		k := 1 + int(rng.bounded(11))
		mode := allModes[rng.bounded(4)]

		x := make([]float32, n)
		y := make([]float32, n)
		h := make([]float32, k)
		for i := 0; i < n; i++ {
			x[i] = rng.sampleF32()
			y[i] = rng.sampleF32()
		}
		for i := 0; i < k; i++ {
			h[i] = rng.sampleF32()
		}
		alpha := rng.sampleF32()
		beta := rng.sampleF32()

		idOut, err := Conv1D(x, []float32{1.0}, mode)
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, idOut, x, 1e-6)

		comb := make([]float32, n)
		for i := 0; i < n; i++ {
			comb[i] = alpha*x[i] + beta*y[i]
		}
		lhs, err := Conv1D(comb, h, mode)
		if err != nil {
			t.Fatal(err)
		}
		cx, err := Conv1D(x, h, mode)
		if err != nil {
			t.Fatal(err)
		}
		cy, err := Conv1D(y, h, mode)
		if err != nil {
			t.Fatal(err)
		}
		rhs := make([]float32, n)
		for i := 0; i < n; i++ {
			rhs[i] = alpha*cx[i] + beta*cy[i]
		}
		assertClose(t, lhs, rhs, 1e-4)
	}
}

func TestPBTSepConv2DMatchesConv2DOuterProduct(t *testing.T) {
	rng := newSplitMix64(0xD504_4444_5555_6666)
	for iter := 0; iter < 60; iter++ {
		h := 3 + int(rng.bounded(12))
		w := 3 + int(rng.bounded(12))
		maxKH := h
		if maxKH > 5 {
			maxKH = 5
		}
		maxKW := w
		if maxKW > 5 {
			maxKW = 5
		}
		kh := 1 + int(rng.bounded(uint64(maxKH)))
		kw := 1 + int(rng.bounded(uint64(maxKW)))
		mode := allModes[rng.bounded(4)]

		img := make([]float32, h*w)
		for i := range img {
			img[i] = rng.sampleF32()
		}
		hk := make([]float32, kw)
		for i := range hk {
			hk[i] = rng.sampleF32()
		}
		vk := make([]float32, kh)
		for i := range vk {
			vk[i] = rng.sampleF32()
		}
		outer := outerProduct(vk, hk)

		viaSep, err := SepConv2D(img, hk, vk, uint32(h), uint32(w), mode)
		if err != nil {
			t.Fatal(err)
		}
		via2D, err := Conv2D(img, outer, uint32(h), uint32(w), uint32(kh), uint32(kw), mode)
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, viaSep, via2D, 1e-4)
	}
}

func TestPBTKernelNormalizationAndDCPreservation(t *testing.T) {
	rng := newSplitMix64(0xD504_7777_8888_9999)
	for iter := 0; iter < 50; iter++ {
		half := uint32(rng.bounded(7))
		size := 2*half + 1
		sigma := float32(0.25) + (float32(rng.nextU64()&0xFFFF)/65535.0)*5.0

		gk, err := GaussianBlurKernel(sigma, size)
		if err != nil {
			t.Fatal(err)
		}
		if len(gk) != int(size) {
			t.Fatalf("got len %d, want %d", len(gk), size)
		}
		var gSum float32
		for _, v := range gk {
			if !isFinite32(v) || v < 0 {
				t.Fatalf("bad Gaussian tap %v", v)
			}
			gSum += v
		}
		if !approxEq(gSum, 1.0, 1e-5) {
			t.Fatalf("Gaussian sum %g != 1", gSum)
		}

		bk, err := BoxBlurKernel(size)
		if err != nil {
			t.Fatal(err)
		}
		var bSum float32
		for _, v := range bk {
			bSum += v
		}
		if !approxEq(bSum, 1.0, 1e-5) {
			t.Fatalf("box sum %g != 1", bSum)
		}

		amount := (float32(rng.nextU64()&0xFFFF) / 65535.0) * 4.0
		sk, err := SharpenKernel(amount)
		if err != nil {
			t.Fatal(err)
		}
		var sSum float32
		for _, v := range sk {
			sSum += v
		}
		if !approxEq(sSum, 1.0, 1e-5) {
			t.Fatalf("sharpen sum %g != 1", sSum)
		}
	}
}

func TestPBTBytesRoundTripParity(t *testing.T) {
	rng := newSplitMix64(0xD504_AAAA_BBBB_CCCC)
	for iter := 0; iter < 40; iter++ {
		n := 1 + int(rng.bounded(32))
		k := 1 + int(rng.bounded(7))
		mode := uint32(rng.bounded(4))

		sig := make([]float32, n)
		ker := make([]float32, k)
		for i := range sig {
			sig[i] = rng.sampleF32()
		}
		for i := range ker {
			ker[i] = rng.sampleF32()
		}

		gotB, err := Conv1DBytes(encodeFloat32LE(sig), encodeFloat32LE(ker), mode)
		if err != nil {
			t.Fatal(err)
		}
		got, err := decodeFloat32LE(gotB, "got")
		if err != nil {
			t.Fatal(err)
		}
		want, err := Conv1D(sig, ker, BoundaryMode(mode))
		if err != nil {
			t.Fatal(err)
		}
		assertClose(t, got, want, 0)
	}
}
