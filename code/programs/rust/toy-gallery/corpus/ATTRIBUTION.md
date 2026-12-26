# Attribution and licenses of the fetched corpora

`corpora.tsv` pins every fetched file by URL, size and SHA-256. The only
third-party files stored in this repository are the unchanged copies under
`fixtures/`: PngSuite/libpng PNGs and libjpeg-turbo test images, each directory
with its licence files, and five CC0 OpenGameArt GIFs. `fixtures/SOURCES.tsv`
records the digest, licence and source of each. Except for the fetch-only corpora below, a file (or a minimized piece of one)
copied into a
codec's `tests/fixtures/` must carry its attribution and license text and say
what was changed. No endorsement by any author is implied; all material is
provided without warranty.

## Fetch-only corpora

`exif-samples`, `pillow-tests` and `giflib-pics` hold pictures whose origin or
licence is mixed or cannot be checked. They are decode input only:

- never committed to this repository;
- never redistributed, including in a report artifact;
- never minimized into a fixture.

A reproducer found in one of them is re-created as a synthetic file, or derived
from a CC0 or CC BY source, before it is committed.

## exif-samples — CC BY-SA 4.0 for contributions, other files mixed (fetch only)
<https://github.com/ianare/exif-samples> at the commit pinned in `corpora.tsv`.
Its README states CC BY-SA 4.0 for user-contributed images; `jpg/README` says
most camera files are scaled-down Wikimedia Commons pictures with their own
licences, which have not been checked.

## cauliflower — CC BY 4.0
"Cauliflower Image Dataset: curd quality and disorder classes (701 smartphone
images)", (c) 2026 Abuhena Hossen Sagorika, Maskur Al Shal Sabil, S.M. Jahangir
Alam (Bangladesh Army University of Science and Technology).
<https://zenodo.org/records/24390823>, DOI 10.5281/zenodo.24390823.
License: <https://creativecommons.org/licenses/by/4.0/>.
The nightly job also makes re-encoded variants (progressive, restart, sampling,
arithmetic, grey, orientation tag). Those are modified copies; they are not
kept after the run.

## bioformats-exif — CC BY 4.0
"JPEG EXIF GPS metadata test dataset for Bio-Formats", Daniel Olvera Cabrera.
<https://zenodo.org/records/25042713>, DOI 10.5281/zenodo.25042713.
License: <https://creativecommons.org/licenses/by/4.0/>. Unmodified.

## libpng-suite — libpng-2.0 and PngSuite
libpng 1.6.43 source from the Ubuntu archive. `contrib/pngsuite`: (c) Willem
van Schaik 1999, 2011, 2012; `ftbbn0g01.png` and `ftbbn0g02.png` by Glenn
Randers-Pehrson, 2012. "Permission to use, copy, modify, and distribute these
images for any purpose and without fee is hereby granted."

## giflib-pics — MIT, pictures of mixed origin (fetch only)
giflib 5.2.2 source from the Ubuntu archive, license in `COPYING`. `pic/NOTES`
says only one picture was made by the author and others were posted to Usenet,
so none is copied into the repository.

## libjpeg-turbo-testimages — IJG, BSD-3-Clause, zlib
libjpeg-turbo 2.1.5 source from the Ubuntu archive. A copied image ships with
`README.ijg` and `LICENSE.md`; documentation must say "this software is based
in part on the work of the Independent JPEG Group".

## pillow-tests — MIT-CMU, pictures of mixed origin (fetch only)
Pillow 13.0.0 source distribution from PyPI, (c) 1997-2011 Secret Labs AB,
(c) 1995-2011 Fredrik Lundh and contributors, (c) 2010 Jeffrey "Alex" Clark
and contributors. The project license does not establish the origin of every
test picture, so none is copied into the repository.

## oga-cc0 — CC0 1.0
`nyuuzyou/OpenGameArt-CC0` on Hugging Face, revision
9c26738cbece58950c8208debb0d3f257fa7c975 (dataset card: CC0-1.0). Two byte
ranges of two zips. <https://creativecommons.org/publicdomain/zero/1.0/>.
