- **Citation spans that were not on their pages** (#15324, #15354, #15151, #14070). No `trust` value
  changed and no row was added or removed.
  - `earth-science/soil-texture-class`: the clay span now keeps the page's no-break space; silt and
    sand rows carry their own sentences.
  - `geometry/angle-types`, `geometry/angle-pairs`: the Unicode degree transcriptions are replaced by
    the page's own TeX, and each row carries its own sentence.
  - `language/contraction`: the invented `don't = do not` is replaced by the article's definition
    sentence, which grounds no individual row; the table cells stay a transcription (#13934).
  - `chemistry/acids-bases`, `chemistry/lab-equipment`, `chemistry/ph-scale`: the composed digests are
    replaced by sentences the page carries.
  - `nutrition/vegetable-subgroup` is marked unverifiable in its header (#13902, still open):
    www.myplate.gov did not allow its robots.txt to be read, so the authored summary is unchanged.
