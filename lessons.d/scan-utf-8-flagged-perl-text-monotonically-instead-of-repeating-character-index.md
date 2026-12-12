---
category: Perl
---

# Scan UTF-8 flagged Perl text monotonically instead of repeating character-index substr

When a Perl scalar has its UTF-8 flag set, repeated `substr($source, $index, 1)`
at increasing character indexes can repeatedly locate character boundaries in
the encoded buffer. A parser loop that looks linear on ASCII can therefore do
superlinear work on ordinary multilingual text.

For validation, use a sequential `/g` character scan and maintain an explicit
character counter for diagnostics. When the grammar recognizes only ASCII
syntax, validate the Unicode scalar sequence once, normalize on a private
copy, then encode that copy to UTF-8 bytes once. Scan those bytes using
monotonic byte indexes; ASCII delimiters retain their exact values. Decode
completed text and attribute byte slices once before publishing them. This
keeps Perl character offsets for Unicode errors while preserving linear work
for parser scanning and text accumulation.

The HWEB14 parser exposed this cost: repeatedly slicing a 7,000-character
UTF-8-flagged paragraph took about 0.4 seconds in the local benign scaling
probe. The fix validates with a sequential regex scan, scans a single encoded
snapshot, and decodes each finalized text/attribute value once.
