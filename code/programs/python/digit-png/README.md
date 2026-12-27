# coding-adventures-digit_png

A dependency-light, deterministic Python classifier for choosing between two
caller-labeled PNG digit prototypes. The input path uses the repository's
PNG decoder and image operations, then compares fixed 8×8 binary features.

```python
from digit_png import classify_png, extract_png_features

features = extract_png_features(png_bytes)  # 64 row-major 0/1 values
label, (distance_to_zero, distance_to_one) = classify_png(query, zero, one)
```

The prototypes are passed explicitly in zero-then-one order. A distance tie
returns `"abstain"`. Inputs are limited to 8192 bytes and 32×32 decoded
pixels, and must be opaque and contain foreground ink. Features use linear
light Rec. 709 grayscale before thresholding, so an encoded mid-green pixel
can remain background while a dark stroke becomes ink. See the
[NN-digit-png specification](../../../specs/NN-digit-png/README.md) for the
preprocessing and rounding rules.
