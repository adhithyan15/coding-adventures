# ftl-metadata-record-reader (Go)

This pure reader first captures one page through the protected physical reader,
then asks the mixed metadata classifier to interpret the detached bytes.
Its outer completed-erase value is the generation of the page's physical
metadata block; record generation fields remain inside the selected record.

Run the line-based BUILD commands with Go 1.26 and GOTOOLCHAIN=local. The
module uses local first-party dependencies only.
