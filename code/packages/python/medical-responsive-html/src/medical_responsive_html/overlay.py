"""One prospective render-only repair of the exact accepted release HTML.

Pure bytes only: no browser, filesystem, loader, model, selection or authority.
Both arms receive exactly this UI; future selected weights remain the original
strict export's responsibility. Unknown source epochs fail closed.
"""

from hashlib import sha256

BASE_SHA = "8423c50caa420c3168ebec79f30d3f648e3f9c83beb1a58c338d273f69a43c1f"
RESULT_SHA = "7c3361fe204e5da3cc2c74b1ef9f19e12696f61cf848aecf29ae106d506df0d4"
REPLACEMENTS = (
    (
        b"select{border:",
        b"select{display:block;width:100%;max-width:100%;min-width:0;min-height:44px;border:",
    ),
    (
        b"margin:18px 0 0 12px",
        b"display:block;max-width:100%;min-height:44px;white-space:normal;margin:18px 0 0",
    ),
    (
        b"grid-template-columns:repeat(3,1fr)",
        b"grid-template-columns:repeat(3,minmax(0,1fr))",
    ),
    (
        b".metric div{background:",
        b".metric div{min-width:0;overflow-wrap:anywhere;background:",
    ),
    (
        b"</style>",
        (
            b"@media(max-width:480px){main{padding:24px 16px}.panel{padding:18"
            b"px}.metric{grid-template-columns:1fr}}\n</style>"
        ),
    ),
    (
        (
            b'<select id="budget"><option value="1">1 \xc2\xb7 demonstrate paging an'
            b'd eviction</option><option value="2">2 \xc2\xb7 retain both experts af'
            b"ter loading</option></select><button"
        ),
        (
            b'<select id="budget" aria-describedby="budget-help"><option value'
            b'="1">1 expert</option><option value="2">2 experts</option></sele'
            b'ct><p id="budget-help" class="muted">One slot demonstrates pagin'
            b"g and eviction. Two slots retain both experts after loading.</p>"
            b"<button"
        ),
    ),
    (
        b'<pre id="raw"></pre>',
        (
            b'<p id="raw-help" class="muted">Structured evidence can be scroll'
            b"ed within this region. Focus the region to use arrow keys.</p><p"
            b're id="raw" tabindex="0" role="region" aria-label="Full structur'
            b'ed extraction result" aria-describedby="raw-help"></pre>'
        ),
    ),
)


def _section(raw: bytes, start: bytes, end: bytes) -> bytes:
    if raw.count(start) != 1 or raw.count(end) != 1:
        raise ValueError("closed source section required")
    return raw.split(start, 1)[1].split(end, 1)[0]


def overlay_receipt(base: bytes, result: bytes) -> dict[str, object]:
    """Verify independently supplied output before accepting a source receipt."""
    if type(base) is not bytes or len(base) != 6587 or sha256(base).hexdigest() != BASE_SHA:
        raise ValueError("exact accepted base HTML required")
    if type(result) is not bytes or len(result) > 16384:
        raise ValueError("bounded result bytes required")
    sections = {}
    for name, start, end in (
        ("script", b"<script>", b"</script>"),
        ("textarea", b'<textarea id="source" spellcheck="false">', b"</textarea>"),
    ):
        raw = _section(result, start, end)
        if raw != _section(base, start, end):
            raise ValueError("behavior/source text changed")
        sections[name] = sha256(raw).hexdigest()
    if sha256(result).hexdigest() != RESULT_SHA:
        raise ValueError("exact prospective render result differs")
    return {
        "format": "medical-responsive-html/1",
        "base_sha256": BASE_SHA,
        "result_sha256": RESULT_SHA,
        "sections": sections,
        "model_selection": False,
        "clinical_validation": False,
    }


def responsive_html(raw: bytes) -> bytes:
    if type(raw) is not bytes or len(raw) != 6587 or sha256(raw).hexdigest() != BASE_SHA:
        raise ValueError("exact accepted base HTML required")
    result = raw
    for before, after in REPLACEMENTS:
        result = result.replace(before, after)
    overlay_receipt(raw, result)
    return result
