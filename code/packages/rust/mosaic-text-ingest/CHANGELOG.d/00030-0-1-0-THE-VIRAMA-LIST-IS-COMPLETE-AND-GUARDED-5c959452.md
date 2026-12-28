### 0.1.0: the virama list is complete and guarded

- U+1612F (Gurung Khema tholhoma) was missing from the virama list, so a
  removal after it was accepted. Added.
- A test now compares the list with `unicode-normalize`'s combining class 9
  (Unicode 17) over every scalar value. `unicode-normalize` is a
  dev-dependency only.
- Kirat Rai vowel signs are now treated as Korean vowels, so a removal between
  a leading consonant and one of them is refused.
- The unguarded grapheme-break lists say where they came from.
