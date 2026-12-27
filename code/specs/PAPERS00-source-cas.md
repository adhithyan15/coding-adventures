# Historical papers source archive

The source archive supports review of historical claims against exact edition
bytes. A paper can have more than one scan or transcription. Each file has
its own content identity, and each claim points to the specific text used for
its evidence.

## Intake and citation

Store acquired bytes under `cas/objects/sha256/<full SHA-256>`. Treat these
paths as binary in Git so checkout preserves the exact bytes. Register the
text used by the [papers verifier](data/papers/verify_claims.py), including its
byte length and full digest. Require registry paths to be relative to the
papers directory and check that their resolved targets stay within it before
reading source bytes. Record the source URL, edition, contributor roles,
acquisition date, and observable OCR defects in the source record. When a
paper is a byte slice of a larger OCR file, record the parent digest and the
half-open byte interval that reproduces the slice. Record the scan digest and
printed page references so a reviewer can inspect the original image.

An anchor carries the claim ID, blob digest, zero-based half-open start and
end byte offsets, and the full SHA-256 of the slice. Verify that the recorded
interval is within the identified blob and that the extracted bytes match the
claim's quoted text. Inspect short or repeated text in context on the source
page. OCR search can suggest a passage in another transcription, after which
a reviewer can record a new anchor for that transcription.

## Redistribution

Store the basis for distribution with each edition or artifact. Check whether
the original publication, the specific scan or transcription, and any
included third-party additions can be redistributed on the intended host.
Keep an unresolved source out of a public export pending rights confirmation.
Record existing references to such sources so their review history remains
available.

A public release includes an inventory with paths, lengths, and digests, a
dataset card describing the sources and rights, and the claims and anchors
that refer to included objects. Pin the hosted revision and verify the
download in a clean directory, including every inventory digest and anchor.
The repository's [Hugging Face release record for historical evidence](data/medical-shorthand/EVIDENCE_RELEASE.md)
shows how to record the host revision and readback receipt.

## Complete subfield releases

A release covers one named field or subfield. Freeze a bibliography and its
search cutoff before publication. Record the dates and document types in
scope, the catalogs searched, and how editions, translations, plates and
errata are identified. Report an intake status for every work and edition.
A complete full-source release has verified, redistribution-cleared source
files for every required entry in the frozen bibliography. The dataset card
reports the total entries and files verified. Document any gaps while
preparing a release and resolve them before claiming full-source coverage.

The first candidate is published primary literature on the Analytical
Engine through 1910. Include accounts that directly describe the design,
programming, funding decisions or construction. Use the 1842 Menabrea
paper and its 1843 English edition, the 1864 Babbage account, the British
Association's 1878 report, and Henry Babbage's 1888 and 1910 papers as
bibliographic leads. Check the collected 1889 edition and the institutional
records before freezing the inventory. [Historical documents index](https://www.fourmilab.ch/babbage/contents.html)
· [1889 edition catalog record](https://openlibrary.org/books/OL52456478M)

The [working Analytical Engine catalog](data/papers/catalogs/analytical-engine-through-1910.json)
records the candidate editions, acquired object identities, claim anchors and
source gaps. Its object paths are relative to the field CAS root. The verified
full-volume scans and OCR files are staged for the eventual corpus deposit.

## Public-domain pilot

Use the 1843 London printing of Menabrea and Lovelace's Analytical Engine paper
to test the archive layout. Keep the paper queue's historical showcases in
their current order. The pilot supplies an exact article slice, three claims
checked against page images, and explicit byte anchors for review. The papers
verifier continues to check the existing Turing claims alongside the pilot.

Run `python3 code/specs/data/papers/verify_claims.py` and
`python3 code/specs/data/papers/render_adj.py --check` after importing the pilot.
