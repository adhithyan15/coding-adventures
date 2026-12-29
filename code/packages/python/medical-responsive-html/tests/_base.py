"""Verbatim synthetic accepted HTML byte fixture; never executed as a page."""

BASE = (
    b'<!doctype html>\n<html lang="en">\n<head>\n<meta charset="utf-8"><m'
    b'eta name="viewport" content="width=device-width,initial-scale=1"'
    b">\n<title>Pool of Experts \xc2\xb7 Research prototype</title>\n<style>\n:"
    b"root{font:16px/1.5 system-ui,sans-serif;color:#18312c;background"
    b":#f4f6f2}*{box-sizing:border-box}body{margin:0}main{max-width:11"
    b"60px;margin:auto;padding:36px 24px}h1{font-size:40px;line-height"
    b":1.1;letter-spacing:-1.8px;margin:8px 0 16px}h2{font-size:19px;m"
    b"argin:0 0 14px}.eyebrow{font-size:12px;letter-spacing:2px;text-t"
    b"ransform:uppercase;color:#547265}p{max-width:820px}.notice{paddi"
    b"ng:12px 16px;background:#fff5df;border:1px solid #e8d7ae;border-"
    b"radius:10px;font-size:14px}.grid{display:grid;grid-template-colu"
    b"mns:1fr 1.1fr;gap:24px;margin-top:24px}.panel{background:white;b"
    b"order:1px solid #d5dfd7;border-radius:14px;padding:22px;min-widt"
    b"h:0}textarea{width:100%;min-height:285px;resize:vertical;font:14"
    b"px/1.65 ui-monospace,monospace;padding:14px;border:1px solid #bd"
    b"cfc4;border-radius:8px;color:inherit}label{display:block;font-si"
    b"ze:14px;font-weight:600;margin:14px 0 6px}select,button{font:inh"
    b"erit;border-radius:8px;padding:10px 14px}select{border:1px solid"
    b" #bdcfc4;background:white}button{background:#155643;border:0;col"
    b"or:white;cursor:pointer;margin:18px 0 0 12px}button:disabled{opa"
    b"city:.5;cursor:wait}.chips{display:flex;flex-wrap:wrap;gap:8px;m"
    b"argin:12px 0}.chip{background:#edf4ef;border-radius:20px;padding"
    b":5px 11px;font-size:13px}.metric{display:grid;grid-template-colu"
    b"mns:repeat(3,1fr);gap:8px}.metric div{background:#f1f5f0;padding"
    b":12px;border-radius:9px}.metric strong{display:block;font-size:2"
    b"3px}.metric small{font-size:12px}.frame{padding:13px 0;border-to"
    b"p:1px solid #e0e7e1}.frame blockquote{margin:5px 0;padding:5px 1"
    b"0px;border-left:3px solid #67a58c;font-family:ui-monospace,monos"
    b"pace;overflow-wrap:anywhere}.muted{font-size:13px;color:#5d6e65}"
    b".event{padding:6px 0;font:13px/1.5 ui-monospace,monospace;border"
    b"-top:1px solid #edf1ed}pre{max-height:400px;overflow:auto;font-s"
    b"ize:12px;white-space:pre-wrap}details{margin-top:16px}#error{col"
    b"or:#96362d;font-weight:600}@media(max-width:780px){.grid{grid-te"
    b"mplate-columns:1fr}h1{font-size:32px}.metric{grid-template-colum"
    b'ns:repeat(3,1fr)}}\n</style>\n</head>\n<body><main>\n<div class="eye'
    b'brow">CPU inference \xc2\xb7 Models paged from local disk</div>\n<h1>Po'
    b"ol of Experts</h1>\n<p>A small triage model routes self-contained"
    b" events to a MYCIN observation reader or a medication/allergy re"
    b"ader. The cache below shows actual loads, hits and evictions.</p"
    b'>\n<p class="notice">Research prototype with synthetic, unreviewe'
    b"d labels. The repaired medication expert scored 46.6% raw / 54.4"
    b"% grounded joint F1 on the fresh test. Its novel-composition str"
    b"atum remains at 0%. This interface demonstrates routing and load"
    b"ing; it is not a clinical tool. Use synthetic examples.</p>\n<div"
    b' class="grid"><section class="panel">\n<h2>Source document</h2><l'
    b'abel for="source">Original text</label>\n<textarea id="source" sp'
    b'ellcheck="false">\xe6\x84\x9f\xe6\x9f\x93\xe7\x97\x87 / Infection:\nPatient has fever.\nMed'
    b"ications:\npatient current on warfarin\nAllergies:\npatient now pen"
    b"icillin allergy\nFindings:\nPatient has fever.</textarea>\n<label f"
    b'or="budget">Maximum resident experts</label><select id="budget">'
    b'<option value="1">1 \xc2\xb7 demonstrate paging and eviction</option><'
    b'option value="2">2 \xc2\xb7 retain both experts after loading</option>'
    b'</select><button id="run">Run extraction</button>\n<p class="mute'
    b'd">Neutral headings guide display. The learned router scans even'
    b"t text. Context-bearing headers and events over 128 bytes remain"
    b" unresolved. Source text is not saved by this demo server.</p><p"
    b' id="error" role="alert"></p>\n</section><section class="panel" a'
    b'ria-live="polite"><h2>Current model cache</h2><div id="cache" cl'
    b'ass="chips"><span class="chip">Experts not loaded yet</span></di'
    b'v><div class="metric"><div><strong id="loads">\xe2\x80\x94</strong><small'
    b'>loads this request</small></div><div><strong id="hits">\xe2\x80\x94</str'
    b"ong><small>cache hits this request</small></div><div><strong id="
    b'"latency">\xe2\x80\x94</strong><small>milliseconds</small></div></div><h2'
    b' style="margin-top:24px">Grounded frames</h2><div id="frames" cl'
    b'ass="muted">Run the document to inspect original-byte evidence.<'
    b'/div></section></div>\n<div class="grid"><section class="panel"><'
    b'h2>Paging trace</h2><div id="events" class="muted">No inference '
    b'request yet.</div></section><section class="panel"><h2>Routes an'
    b'd unresolved source</h2><div id="routes" class="muted">No infere'
    b"nce request yet.</div><details><summary>Full structured result</"
    b'summary><pre id="raw"></pre></details></section></div>\n</main>\n<'
    b"script>\nconst $=id=>document.getElementById(id);\nfunction line(p"
    b"arent,text,cls){const node=document.createElement('div');node.cl"
    b"assName=cls||'';node.textContent=text;parent.appendChild(node);r"
    b"eturn node;}\n$('run').addEventListener('click',async()=>{\n $('ru"
    b"n').disabled=true;$('error').textContent='';\n try{\n  const respo"
    b"nse=await fetch('/api/extract',{method:'POST',headers:{'Content-"
    b"Type':'application/json'},body:JSON.stringify({text:$('source')."
    b"value,max_resident:Number($('budget').value)})});\n  const payloa"
    b"d=await response.json();if(!response.ok)throw new Error(payload."
    b"error||'Extraction failed');const r=payload.result;\n  $('cache')"
    b".replaceChildren();for(const name of r.cache.resident_experts)li"
    b"ne($('cache'),name+' \xc2\xb7 resident','chip');\n  $('loads').textCont"
    b"ent=r.cache_delta.loads;$('hits').textContent=r.cache_delta.cach"
    b"e_hits;$('latency').textContent=(1000*r.seconds).toFixed(1);\n  $"
    b"('frames').replaceChildren();for(const item of r.grounded.items)"
    b"{const card=line($('frames'),`${item.predicate}: ${item.value} \xc2"
    b"\xb7 ${item.polarity} \xc2\xb7 ${item.subject} \xc2\xb7 ${item.time}`,'frame');"
    b"const quote=document.createElement('blockquote');quote.textConte"
    b"nt=item.quote;card.appendChild(quote);line(card,`UTF-8 bytes [${"
    b"item.span.start}, ${item.span.end}) \xc2\xb7 occurrence ${item.occurre"
    b"nce}`,'muted');}if(!r.grounded.items.length)line($('frames'),'No"
    b" grounded frame emitted. See unresolved source.');\n  $('events')"
    b".replaceChildren();for(const event of r.cache_events)line($('eve"
    b"nts'),`${event.event}: ${event.expert}${event.seconds===undefine"
    b"d?'':' \xc2\xb7 '+(1000*event.seconds).toFixed(1)+' ms'}`,'event');\n  "
    b"$('routes').replaceChildren();for(const route of r.routes)line($"
    b"('routes'),`[${route.start}, ${route.end}) ${route.status} \xe2\x86\x92 $"
    b"{route.routes.join(', ')||'no expert'}`,'event');line($('routes'"
    b"),`${r.grounded.uninterpreted.length} uncovered source spans rem"
    b"ain explicit.`,'muted');\n  $('raw').textContent=JSON.stringify(r"
    b",null,2);\n }catch(error){$('error').textContent=error.message;}f"
    b"inally{$('run').disabled=false;}\n});\n</script></body></html>\n"
)
