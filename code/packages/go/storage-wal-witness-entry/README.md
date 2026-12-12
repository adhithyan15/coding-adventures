# WAL witness entry

`DecodePage` first applies the established legacy WAL page decoder. It returns
ordinary records and vacancy unchanged. Only the exact legacy record-kind
refusal with kind byte `4` at the already-validated payload offset is retried
through the opt-in commit-witness page decoder. Other unknown tags and all
earlier framing, width, and padding errors keep their legacy refusal identity.

Each successful result contains either `Record` or `Witness`; the other field
is zero. A refusal returns a zero `Entry`, `false`, and the first error. Legacy
page-image bytes are detached by the lower record decoder.
