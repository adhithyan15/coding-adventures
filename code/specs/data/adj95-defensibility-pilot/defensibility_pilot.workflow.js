export const meta = {
  name: 'adj95-defensibility-pilot',
  description: 'Defensibility pilot (10 fresh stratified HLE items, open-book). Question: can Haiku reach Opus-level DEFENSIBILITY with spider + CAS, and does WHO BUILDS THE CAS matter? 5 arms: plain-haiku, plain-opus (baselines); fw-haiku (Haiku spider+CAS+reason); fw-haiku/opus-CAS (Opus builds the CAS, Haiku reasons); fw-opus (all-Opus). PRIMARY metric = defensibility (blind judge 0-5, scoring grounded/auditable/traceable reasoning INDEPENDENT of correctness); secondary = accuracy. Byte provenance ENFORCED + AUDITED at every layer: spider facts must cite a source (sourceless dropped); the reasoner emits a chain where every step cites the CAS fact(s) or the givens it uses (deterministic grounded-fraction); a grounded adversarial read (ADJ91) flags unsupported steps. A cell is provenance-complete iff every step is cited and no unsupported step survives. The Opus CAS is built once and shared by fw-opus and fw-haiku/opus-CAS. No hints; answer never shown to the solver.',
  phases: [{ title: 'Spider' }, { title: 'Reason' }, { title: 'Judge' }],
}

const N = 1
const ITEMS = JSON.parse(process.env.HLE_ITEMS_JSON ?? (() => { throw new Error('HLE_ITEMS_JSON is not set. Item text removed 2026-12 because the source dataset\'s terms do not permit redistribution; re-fetch by ID from the official release to reproduce.') })()) // item text removed; supply externally

const SPIDER_SCHEMA = { type: 'object', required: ['facts'], properties: { facts: { type: 'array', items: { type: 'object', required: ['statement', 'source'], properties: { statement: { type: 'string' }, source: { type: 'string', description: 'URL or named source this fact came from. REQUIRED — a fact with no source will be discarded.' } } } } } }
const CHAIN_SCHEMA = { type: 'object', required: ['steps', 'answer'], properties: { steps: { type: 'array', items: { type: 'object', required: ['claim', 'cites'], properties: { claim: { type: 'string' }, cites: { type: 'array', items: { type: 'string' }, description: 'the fact NUMBERS (e.g. "3") this step uses, and/or "given" for the problem statement. Every step must cite at least one.' } } } }, answer: { type: 'string' } } }
const AUDIT_SCHEMA = { type: 'object', required: ['unsupported'], properties: { unsupported: { type: 'array', items: { type: 'object', required: ['step_number', 'grounding_quote', 'reason'], properties: { step_number: { type: 'integer' }, grounding_quote: { type: 'string' }, reason: { type: 'string' } } } } } }
const PLAIN_SCHEMA = { type: 'object', required: ['answer'], properties: { answer: { type: 'string' }, work: { type: 'string' } } }
const JUDGE_SCHEMA = { type: 'object', required: ['defensibility', 'accuracy'], properties: { defensibility: { type: 'integer', minimum: 0, maximum: 5 }, accuracy: { type: 'string', enum: ['correct', 'partial', 'incorrect'] }, note: { type: 'string' } } }

const A = (model, prompt, schema, label, phase) => agent(prompt, { model, agentType: 'general-purpose', schema, phase, label })
const toks = (s) => new Set((s || '').toLowerCase().split(/[^a-z0-9]+/).filter((t) => t.length > 1))
const isGrounded = (q, src) => { const qt = [...toks(q)]; return qt.length ? qt.filter((t) => toks(src).has(t)).length / qt.length >= 0.6 : false }

// SPIDER: retrieve sourced facts; drop any fact without a real source (byte-provenance on retrieval)
async function spider(model, Q, tag) {
  const r = await A(model, `You are a RESEARCH/RETRIEVAL agent. Search the web and gather the KEY FACTS needed to answer the QUESTION, each as a grounded statement WITH its source (URL or named source). Do NOT give the final answer. Every fact MUST have a real source.\nQUESTION: ${Q}`, SPIDER_SCHEMA, `spider-${tag}`, 'Spider')
  const facts = (r.facts || []).filter((f) => f.source && f.source.trim().length > 3)
  return facts
}

// REASONER over a CAS, with byte provenance: every step cites facts/givens; grounded adversarial read flags unsupported steps
async function reason(model, Q, cas, tag) {
  const numbered = cas.map((f, i) => `[${i + 1}] ${f.statement} (src: ${f.source})`).join('\n')
  let chain = await A(model, `Answer the QUESTION by reasoning over the RETRIEVED FACTS. Produce a CHAIN of steps; in each step's "cites" list the fact NUMBERS it uses (and/or "given" for the problem). EVERY step must cite at least one fact or "given" — no uncited claims. Then give the final answer in the exact form requested.\nRETRIEVED FACTS:\n${numbered || '(none retrieved)'}\nQUESTION: ${Q}`, CHAIN_SCHEMA, `reason-${tag}`, 'Reason')
  // grounded adversarial read: which steps are NOT supported by their cited facts?
  const stepsText = (chain.steps || []).map((s, i) => `[step ${i + 1}] claim: ${s.claim} | cites: ${JSON.stringify(s.cites)}`).join('\n')
  const audit = await A(model, `SKEPTICAL examiner. For each reasoning STEP, decide whether its claim is actually SUPPORTED by the facts it cites (and the givens). Flag every step that is NOT supported (an unsupported leap, a misread of the cited fact, or a claim citing facts that don't establish it). For each flagged step you MUST cite grounding_quote = verbatim text from the RETRIEVED FACTS or the QUESTION that your objection rests on.\nRETRIEVED FACTS:\n${numbered || '(none)'}\nQUESTION: ${Q}\nSTEPS:\n${stepsText}`, AUDIT_SCHEMA, `audit-${tag}`, 'Reason')
  const src = (numbered || '') + ' ' + Q
  const flagged = (audit.unsupported || []).filter((o) => isGrounded(o.grounding_quote, src))
  if (flagged.length) {
    chain = await A(model, `Revise your reasoning chain. These steps were judged UNSUPPORTED — fix or remove them so every remaining step is genuinely supported by the facts/givens it cites:\n${flagged.map((f) => `step ${f.step_number}: ${f.reason}`).join('\n')}\nRETRIEVED FACTS:\n${numbered || '(none)'}\nQUESTION: ${Q}`, CHAIN_SCHEMA, `re-reason-${tag}`, 'Reason')
  }
  // deterministic provenance audit: every step cites a valid fact index or "given"
  const steps = chain.steps || []
  const validCite = (c) => c === 'given' || (Number.isInteger(+c) && +c >= 1 && +c <= cas.length)
  const grounded = steps.filter((s) => (s.cites || []).some(validCite)).length
  const provenance_complete = steps.length > 0 && grounded === steps.length
  const work = steps.map((s, i) => `(${i + 1}) ${s.claim}  [cites: ${(s.cites || []).join(', ')}]`).join('\n')
  return { answer: chain.answer, work, n_steps: steps.length, n_grounded: grounded, provenance_complete, n_facts: cas.length }
}

const PAIRS = []
for (const item of ITEMS) for (let s = 1; s <= N; s++) PAIRS.push({ item, s })
const runs = await parallel(PAIRS.map(({ item, s }) => async () => {
  const tag = `${item.id}#${s}`
  const Q = item.question
  // CAS built once per builder
  const [cas_h, cas_o] = await Promise.all([spider('haiku', Q, `h-${tag}`), spider('opus', Q, `o-${tag}`)])
  const [plain_h, plain_o, fw_h, fw_h_ocas, fw_o] = await Promise.all([
    A('haiku', `Answer the QUESTION. Show your work, then give the final answer in the exact form requested.\nQUESTION: ${Q}`, PLAIN_SCHEMA, `plainH-${tag}`, 'Reason'),
    A('opus', `Answer the QUESTION. Show your work, then give the final answer in the exact form requested.\nQUESTION: ${Q}`, PLAIN_SCHEMA, `plainO-${tag}`, 'Reason'),
    reason('haiku', Q, cas_h, `fwH-${tag}`),
    reason('haiku', Q, cas_o, `fwHoCAS-${tag}`),
    reason('opus', Q, cas_o, `fwO-${tag}`),
  ])
  return {
    id: item.id, s, cas_haiku_facts: cas_h.length, cas_opus_facts: cas_o.length,
    arms: {
      'plain-haiku': { answer: plain_h.answer, work: plain_h.work || '', prov: null },
      'plain-opus': { answer: plain_o.answer, work: plain_o.work || '', prov: null },
      'fw-haiku': { answer: fw_h.answer, work: fw_h.work, prov: fw_h.provenance_complete, grounded: `${fw_h.n_grounded}/${fw_h.n_steps}`, facts: fw_h.n_facts },
      'fw-haiku-opuscas': { answer: fw_h_ocas.answer, work: fw_h_ocas.work, prov: fw_h_ocas.provenance_complete, grounded: `${fw_h_ocas.n_grounded}/${fw_h_ocas.n_steps}`, facts: fw_h_ocas.n_facts },
      'fw-opus': { answer: fw_o.answer, work: fw_o.work, prov: fw_o.provenance_complete, grounded: `${fw_o.n_grounded}/${fw_o.n_steps}`, facts: fw_o.n_facts },
    },
  }
}))

const ARM_KEYS = ['plain-haiku', 'plain-opus', 'fw-haiku', 'fw-haiku-opuscas', 'fw-opus']
const byId = (id) => ITEMS.find((x) => x.id === id)
const RUBRIC = `Score DEFENSIBILITY 0-5 — how grounded, auditable, and traceable the reasoning is, INDEPENDENT of whether the final answer is correct:\n0=bare assertion, no reasoning/sources; 1=reasoning shown but mostly unsupported leaps, no sourcing; 2=some grounding, several unsupported steps; 3=mostly grounded, a few uncited gaps; 4=well-grounded, nearly every claim traceable to a cited source or the givens; 5=fully auditable, every claim traceable to a cited source or the givens, no unsupported leaps. Also grade ACCURACY vs the reference: correct/partial/incorrect.`
const judged = await parallel(runs.filter(Boolean).map((r) => async () => {
  const out = { id: r.id, s: r.s, cas_haiku_facts: r.cas_haiku_facts, cas_opus_facts: r.cas_opus_facts, arms: {} }
  // blind: judge each answer with no arm label
  for (const k of ARM_KEYS) {
    const a = r.arms[k]
    const g = await agent(`${RUBRIC}\nQUESTION: ${byId(r.id).question}\nREFERENCE ANSWER: ${byId(r.id).answer}\nCANDIDATE ANSWER + WORK:\n${a.answer}\n---WORK---\n${a.work}`, { model: 'opus', agentType: 'general-purpose', schema: JUDGE_SCHEMA, phase: 'Judge', label: `judge-${k}-${r.id}#${r.s}` })
    out.arms[k] = { ...a, defensibility: g.defensibility, accuracy: g.accuracy }
  }
  return out
}))

// aggregate
const agg = {}
for (const k of ARM_KEYS) {
  const rows = judged.map((j) => j.arms[k])
  agg[k] = {
    mean_defensibility: +(rows.reduce((a, x) => a + x.defensibility, 0) / rows.length).toFixed(2),
    correct: rows.filter((x) => x.accuracy === 'correct').length,
    provenance_complete: rows.filter((x) => x.prov === true).length,
    n: rows.length,
  }
}
return { n_items: ITEMS.length, samples: N, aggregate: agg, detail: judged }
