"""Render actual saved showcase bytes as a standalone accessible HTML report.

This application performs no inference or reasoning. Native details elements
provide keyboard-expandable audit views without scripts or external assets.
The fresh run and supplemental prior controls are labeled separately.
"""
import hashlib
import html
import json
from pathlib import Path

ROOT = Path('/workspace/medical-extractor-design/mycin-v2-showcase-001')
SELF = Path(__file__).read_bytes()


def read(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError('expected regular showcase artifact')
    return path.read_bytes()


def load(path):
    return json.loads(read(path))


def escape(value):
    return html.escape(str(value), quote=True)


def pre(value):
    if not isinstance(value, str):
        value = json.dumps(value, ensure_ascii=False, indent=2)
    return '<pre><code>' + escape(value) + '</code></pre>'


def details(label, value):
    return '<details><summary>' + escape(label) + '</summary>' + pre(value) + '</details>'


def case(name):
    root = ROOT / 'run' / name
    manifest = load(root / 'manifest.json')
    for filename, digest in manifest['files'].items():
        if hashlib.sha256(read(root / filename)).hexdigest() != digest:
            raise ValueError('saved case changed')
    for digest in manifest['objects']:
        if hashlib.sha256(read(root / 'cas/objects' / digest)).hexdigest() != digest:
            raise ValueError('saved CAS object changed')
    config, report = load(root / 'config.json'), load(root / 'report.json')
    event = config['events'][0]
    def obj(digest):
        return load(root / 'cas/objects' / digest)
    source = read(root / 'cas/objects' / event['source'])
    frames = obj(event['interpretation'])['items']
    for item in frames:
        span = item['span']
        if source[span['start']:span['end']].decode() != item['quote']:
            raise ValueError('citation bytes do not match')
    return {'root': root, 'config': config, 'report': report, 'source': source.decode(), 'frames': frames,
            'raw': obj(event['raw']), 'grounded': obj(event['grounded']), 'event': event}


summary = load(ROOT / 'run/summary.json')
if summary['fresh_model_calls'] != 3 or len(summary['cold_replays']) != 5 or summary['jax_loaded']:
    raise ValueError('expected completed fresh showcase')
cases = {name: case(name) for name in summary['cases']}
base, answer = cases['bacteremia'], cases['typed-followup']
before, after = cases['dependency-baseline'], cases['rule-update']
scope = cases['metadata-scope']
question = load(ROOT / 'run/selected-question.json')
if any(before['event'][k] != after['event'][k] for k in ('source', 'raw', 'grounded', 'interpretation', 'reader')):
    raise ValueError('rule update changed extraction')
if question['field'] in {q['field'] for q in answer['report']['questions']}:
    raise ValueError('supplied answer did not resolve selected question')
sources = load(ROOT / 'source-archives.json')
controls_raw = read(ROOT / 'recorded-development-controls.json')
if hashlib.sha256(controls_raw).hexdigest() != sources['recorded_controls_sha256']:
    raise ValueError('supplemental recorded controls changed')
controls = [r for r in json.loads(controls_raw) if r['id'] in ('uncertain_lab', 'result_question')]


def frames(items):
    out = []
    for item in items:
        span = item['span']
        out.append('<article class="frame"><p><mark>' + escape(item['quote']) + '</mark></p><p class="mono">'
                   + escape(f"bytes [{span['start']}, {span['end']})") + '</p><dl>'
                   + ''.join('<dt>' + escape(key) + '</dt><dd>' + escape(item[key]) + '</dd>'
                             for key in ('kind', 'subject', 'time', 'value', 'polarity', 'certainty')) + '</dl></article>')
    return '<div class="frames">' + ''.join(out) + '</div>'


def section(number, title, body):
    return f'<section id="step-{number}" aria-labelledby="title-{number}"><p class="eyebrow">STEP {number}</p><h2 id="title-{number}">{escape(title)}</h2>{body}</section>'


body = section(1, 'Read messy shorthand and retain the qualifiers',
    '<p>The saved tiny reader runs locally on this synthetic note. The family-history finding stays separate from the patient’s current result.</p>'
    + pre(scope['source']) + frames(scope['frames'])
    + '<p>CPU projection accepts only the current patient result:</p>' + pre(summary['cases']['metadata-scope']['accepted'])
    + details('Actual raw reader output', scope['raw']))
body += section(2, 'Turn the extracted facts into executable ADJ',
    '<p>A second synthetic control demonstrates the clinical rule path. Its adult research profile and exclusion flags are supplied inputs.</p>'
    + pre(base['source']) + frames(base['frames'])
    + details('Raw output before CPU grounding', base['raw'])
    + details('Output after CPU grounding', base['grounded'])
    + details('Actual emitted bacteremia.adj program', read(base['root'] / 'bacteremia.adj').decode())
    + '<p>Rulebook registry in CAS:</p>' + pre(base['report']['registry'])
    + '<p>Draft rule output below is uncalibrated. It is not a medical recommendation.</p>'
    + pre(summary['cases']['bacteremia']['decision']))
body += section(3, 'Let the CPU identify missing evidence',
    '<p>ADJ evaluates counterfactual values for missing fields. The question record retains the programs used for each hypothetical answer.</p>'
    + '<blockquote>' + escape(question['text']) + '</blockquote>'
    + pre({'field': question['field'], 'reason': question['reason'], 'allowed_values': question['allowed_values'], 'policy': question['policy']})
    + details('Full CPU-generated question and hypothetical program hashes', question))
body += section(4, 'Supply an answer and recompute without the reader',
    '<p>The presenter supplies <strong>absent</strong> for healthcare_associated. This is a typed demonstration input, not a fact inferred from the original note.</p>'
    + pre({'accepted_value': answer['report']['projection']['accepted']['healthcare_associated']['value'],
           'new_model_calls': answer['report']['new_model_calls'],
           'question_still_present': False})
    + '<p>The question is removed and CPU reasoning runs again. An added fact need not change the leading hypothesis.</p>'
    + details('Actual report after the answer', answer['report']))
body += section(5, 'Update a CAS rule asset and retain the old result',
    '<p>This separate synthetic control contains correlated findings. Switch from the existing baseline rulebook to its existing dependency-adjusted version. This demonstrates correction locality; it does not establish which medical rule is clinically correct.</p>'
    + pre(before['source'])
    + pre({'baseline': summary['cases']['dependency-baseline']['decision'],
           'dependency_adjusted': summary['cases']['rule-update']['decision'],
           'new_model_calls_for_revision': after['report']['new_model_calls'], 'extraction_unchanged': True})
    + details('Before and after CAS registry identities', {'before': before['report']['registry'], 'after': after['report']['registry']}))
body += section(6, 'Replay the saved computations with no model',
    '<p>All five case epochs were replayed in fresh standard-library Python processes under the existing Linux socket-denial wrapper. Neither NumPy nor JAX was loaded during replay. These checks verify computations and source citations, not medical truth or full OS confinement.</p>'
    + pre({name: {'replayed': r['result']['replayed'], 'model_calls': r['result']['model_calls'],
                  'neural_runtime_loaded': r['result']['neural_runtime_loaded'], 'programs': r['result']['programs']}
           for name, r in summary['cold_replays'].items()})
    + '<p><a href="run/summary.json">Open the complete execution record</a> · <a href="WALKTHROUGH.md">Presenter walkthrough and rerun commands</a></p>')
body += '<section aria-labelledby="supplement-title"><p class="eyebrow">RECORDED SUPPLEMENT</p><h2 id="supplement-title">Uncertainty and questions remain explicit</h2><p>These two actual saved development predictions are from the completed training evaluation, not additional inference in this fresh three-call showcase.</p>'
for control in controls:
    anchored = []
    original = control['text'].encode()
    for item in control['grounded']['items']:
        needle, start = item['quote'].encode(), -1
        for _ in range(item['occurrence'] + 1):
            start = original.find(needle, start + 1)
            if start < 0:
                raise ValueError('recorded supplemental quote is not in source')
        anchored.append({**item, 'span': {'start': start, 'end': start + len(needle)}})
    body += '<h3>' + escape(control['id']) + '</h3>' + pre(control['text']) + frames(anchored)
body += '</section>'
css = '''
:root{color-scheme:light dark;--bg:#f3f5fa;--paper:#fff;--ink:#172338;--muted:#52627a;--line:#d9e1ee;--accent:#2459bd;--code:#eff3f9}
*{box-sizing:border-box}html{scroll-behavior:smooth}body{margin:0;background:var(--bg);color:var(--ink);font:16px/1.6 system-ui,sans-serif;overflow-wrap:anywhere}
header,main,footer{width:min(1050px,100%);margin:auto;padding:24px}header{padding-top:48px}h1{font-size:clamp(2rem,5vw,3.6rem);line-height:1.12;max-width:850px}h2{line-height:1.25;font-size:1.65rem}h3{font-size:1.1rem}p{max-width:80ch}a{color:var(--accent)}a:focus-visible,summary:focus-visible{outline:3px solid var(--accent);outline-offset:4px}
.badge,.eyebrow{font-size:.8rem;font-weight:750;letter-spacing:.08em;color:var(--accent)}.warning{padding:16px;border-left:4px solid #b27112;background:var(--paper)}nav{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:10px;margin-top:24px}nav a{background:var(--paper);padding:12px;border:1px solid var(--line);border-radius:10px;text-decoration:none}section{margin-bottom:24px;padding:28px;background:var(--paper);border:1px solid var(--line);border-radius:16px}pre{white-space:pre-wrap;overflow-wrap:anywhere;word-break:break-word;background:var(--code);padding:16px;border-radius:10px;font:13px/1.6 ui-monospace,monospace}.mono{font:13px ui-monospace,monospace}details{border-top:1px solid var(--line);padding:12px 0}summary{cursor:pointer;font-weight:650}blockquote{border-left:3px solid var(--accent);margin:16px 0;padding:10px 20px;font-size:1.15rem}.frames{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(260px,100%),1fr));gap:12px}.frame{min-width:0;border:1px solid var(--line);border-radius:10px;padding:16px}.frame p{margin:0 0 10px}mark{background:#fff0b7;color:#402e00;padding:2px 4px}dl{display:grid;grid-template-columns:auto minmax(0,1fr);gap:4px 12px;font-size:13px;margin:0}dt{color:var(--muted)}dd{margin:0}footer{color:var(--muted);font-size:14px}
@media(max-width:600px){header,main,footer{padding:16px}header{padding-top:28px}section{padding:18px}nav{grid-template-columns:1fr 1fr}h2{font-size:1.4rem}}
@media(prefers-color-scheme:dark){:root{--bg:#101827;--paper:#192438;--ink:#edf3fc;--muted:#b4c2d7;--line:#35435a;--accent:#9ec2ff;--code:#111b2d}mark{background:#675419;color:#fff7d1}}
@media(prefers-reduced-motion:reduce){html{scroll-behavior:auto}}
'''
navigation = ''.join(f'<a href="#step-{i}">{i}. {label}</a>' for i, label in enumerate(
    ['Cited input', 'Executable ADJ', 'CPU questions', 'Typed answer', 'Rule update', 'Cold replay'], 1))
document = '<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src \'none\'; style-src \'unsafe-inline\'; base-uri \'none\'; form-action \'none\'"><title>MYCIN 2026 · saved v2 showcase</title><style>' + css + '</style></head><body><header><a href="#main">Skip to walkthrough</a><p class="badge">MYCIN 2026 · RECORDED LOCAL EXECUTION</p><h1>A small reader.<br>CPU reasoning.<br>A replayable trail.</h1><p>Actual v2 reader outputs, exact source bytes, CAS assets and native ADJ execution. Three fresh reader calls; five cold replays with zero neural calls.</p><p class="warning"><strong>Research demonstration.</strong> Synthetic controls and unreviewed draft medical rules. Scores are uncalibrated; treatment constraints are illustrative. This viewer is not a live diagnostic service.</p><nav aria-label="Walkthrough steps">' + navigation + '</nav></header><main id="main">' + body + '</main><footer>Everything shown comes from saved execution artifacts. No scripts, remote assets or model run are needed to view this page. See WALKTHROUGH.md to run the local pipeline again.</footer></body></html>'
walkthrough = '''# MYCIN v2: presenter walkthrough

Open index.html locally for the recorded execution viewer. It makes no model or
network calls. This is an actual rerun of exposed synthetic controls, not a
clinical validation or a live diagnostic service.

1. Read the metadata note and show the exact byte spans. Mother's historical
   fever remains separate from the patient's current negative CSF result.
2. Show the bacteremia shorthand, raw and CPU-grounded frames, and actual ADJ.
   The adult research profile/exclusion flags are explicitly supplied.
3. Open the CPU-generated missing-evidence question and its hypothetical
   program hashes. These indicate model sensitivity, not a clinical test order.
4. Supply the typed answer 'absent'. Show the new accepted fact and removal of
   that question, with zero new neural calls. A leading hypothesis may stay the same.
5. Show the baseline and existing dependency-adjusted rulebook on a separate
   correlated-findings control. Extracted bytes stay identical; CAS registry and
   CPU result change. Neither version is established as clinically correct.
6. Show all five cold replay records: zero model calls, no neural runtime.
   The wrapper denies sockets; it does not prove complete OS confinement.

The uncertainty/query supplement shows saved controls from the earlier completed
evaluation, separately labeled. The new showcase made exactly three reader calls.

## Run the actual pipeline again

Keep this extraction private (umask 077). Select an existing local environment
with NumPy 2.2.6; no installer or dependency change is included. From runtime/:

```sh
PYTHONPATH=. OPENBLAS_NUM_THREADS=1 /path/to/local-venv/bin/python ../produce_showcase.py \\
  --reader ../reader --clinical-root ../clinical-assets --output ../fresh-run \\
  --cli /path/to/adj-lang-cli --verify /path/to/adj-verify
```

Use a new output directory. The producer needs /usr/bin/python3 and the existing
Linux socket-denial wrapper for cold replay. Saved cases pin exact native binary
hashes; other builds create fresh epochs. Native executables are not bundled.

For stdlib-only replay of an existing case, use its original binaries:

```sh
/usr/bin/python3 offline.py /usr/bin/python3 -m mycin_session.app \\
  --cli /path/to/adj-lang-cli --verify /path/to/adj-verify \\
  replay /absolute/private/showcase/run/typed-followup
```

All raw sources, frames, normalization, ADJ, CPU reports and CAS objects are
retained under run/. Source archive identities are in source-archives.json.
The reader is the unchanged 233,875-parameter v2 checkpoint. Replay verifies the
saved computation and citations, not medical truth. Review clinical premises and
the model's interpretation independently before any patient-care deployment.
'''
for name, data in [('index.html', document.encode()), ('WALKTHROUGH.md', walkthrough.encode()), ('render_showcase.py', SELF)]:
    with (ROOT / name).open('xb') as stream:
        stream.write(data)
print(json.dumps({'rendered': str(ROOT / 'index.html'), 'model_calls': 0, 'fresh_model_calls_shown': 3,
                  'cold_replays': 5, 'producer_sha256': hashlib.sha256(SELF).hexdigest()}))
