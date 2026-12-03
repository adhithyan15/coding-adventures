# Changelog

## Unreleased

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`) and invoke `ca-capability-analyzer` directly via `PYTHONPATH`.

## 0.12.0

- Add the bounded HTML 2.0 decimal-reference text decoder with RFC 1866
  document-position and semicolon rules.

## 0.11.0

- Add an HTTP/1.0 request-head profile composed from the bounded request-line
  and ordered header-block APIs, ending exactly at the required blank line.

## 0.10.0

- Add the HTTP/1.0 Content-Length scalar parser with outer SP/HT trimming
  and a documented signed 64-bit teaching limit.

## 0.9.0

- Add the HTTP/1.0 response-head profile composed from the strict status-line
  and ordered header-block APIs.

## 0.8.0

- Add the HTTP/1.0 header-block profile with ordered, separate raw field lines
  and a required final empty line.

## 0.7.0

- Add the byte-preserving HTTP/1.0 single header field-line profile from RFC
  1945, with exact input types and immutable parsed fields.

## 0.6.0

- Add the HTML 2.0 text-only document-shell profile with required TITLE and
  inferred HTML, HEAD, and BODY containers based on RFC 1866.

## 0.5.0

- Add the separately versioned `html2-lists-1995` text-only UL/OL profile,
  preserving required list closure and optional LI end tags from RFC 1866.

## 0.4.0

- Add the strict HTTP/1.0 status-line profile with byte-preserving reason
  phrases and typed immutable results.

## 0.3.0

- Add the versioned HTTP/1.0 request-line subset with exact framing, three
  closed methods, and a restricted ASCII path alphabet.

## 0.2.0

- Add the strict `html2-paragraphs-1995` text-only P/H1 profile, with omitted P
  end handling and explicit H1 closure based on RFC 1866.

## 0.1.0

- Encode and parse HTTP/0.9 request lines and decode completed ASCII responses.
- Parse the archived HTML Tags vocabulary, including omitted list-item ends,
  paragraph markers, early named entities, and literal text sections.
- Verify the wire codec and markup trees using shared JSON vectors.
- Add bounded VER05c/VER06d assurance with independent wire and omitted-`LI`
  oracles, negative controls, and a 2,048-iteration public-export fuzz run.
