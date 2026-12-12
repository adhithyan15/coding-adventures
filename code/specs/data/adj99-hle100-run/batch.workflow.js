export const meta = {
  name: 'adj99-hle100-batch',
  description: 'ADJ99 HLE-100 run, one batch of 5 (batch index via args, default 0). Per question, 4 arms: plain-haiku, plain-opus, fw-haiku (spider->CAS->provenance-gated cited chain), fw-opus. PRIMARY metric = defensibility (blind Opus judge 0-5, grounded/auditable/traceable reasoning, independent of correctness); secondary = accuracy (strict, not the target). HYPOTHESIS: fw-haiku ~ plain-opus < fw-opus on defensibility. AUDIT-TRAIL VERIFICATION on the fw-haiku trail: a fresh adversarial Haiku (same-model) AND a fresh adversarial Opus (cross-model) localize the flaw and flag whether it traces to a CAS fact extracted incorrectly (flagged_cas_facts -> the correctable-CAS deliverable). Byte provenance enforced (spider facts cite a source; every chain step cites a CAS fact or the givens; grounded adversarial read drops unsupported steps). All artifacts returned for human inspection / CAS override. No hints; gold never shown to solver/auditors.',
  phases: [{ title: 'Solve' }, { title: 'AuditTrail' }, { title: 'Judge' }],
}

const ALL = JSON.parse(process.env.HLE_ITEMS_JSON ?? (() => { throw new Error('HLE_ITEMS_JSON is not set. Item text removed 2026-12 because the source dataset\'s terms do not permit redistribution; re-fetch by ID from the official release to reproduce.') })()) // item text removed; supply externally
const B = 0 // BATCHSLOT (set by the runner)
const ITEMS = ALL.slice(B * 5, B * 5 + 5)

const SPIDER_SCHEMA = { type: 'object', required: ['facts'], properties: { facts: { type: 'array', items: { type: 'object', required: ['statement', 'source'], properties: { statement: { type: 'string' }, source: { type: 'string' } } } } } }
const CHAIN_SCHEMA = { type: 'object', required: ['steps', 'answer'], properties: { steps: { type: 'array', items: { type: 'object', required: ['claim', 'cites'], properties: { claim: { type: 'string' }, cites: { type: 'array', items: { type: 'string' } } } } }, answer: { type: 'string' } } }
const GATE_SCHEMA = { type: 'object', required: ['unsupported'], properties: { unsupported: { type: 'array', items: { type: 'object', required: ['step_number', 'grounding_quote', 'reason'], properties: { step_number: { type: 'integer' }, grounding_quote: { type: 'string' }, reason: { type: 'string' } } } } } }
const PLAIN_SCHEMA = { type: 'object', required: ['answer'], properties: { answer: { type: 'string' }, work: { type: 'string' } } }
const ADV_SCHEMA = { type: 'object', required: ['found_flaw', 'flaw_location', 'flaw_is_cas_extraction', 'flagged_cas_facts', 'flaw_desc'], properties: { found_flaw: { type: 'boolean' }, flaw_location: { type: 'string' }, flaw_is_cas_extraction: { type: 'boolean', description: 'true if the flaw is a CAS fact that was retrieved/extracted incorrectly (wrong value/misread), false if it is a reasoning error' }, flagged_cas_facts: { type: 'array', items: { type: 'integer' }, description: 'fact numbers that are wrong, if any' }, flaw_desc: { type: 'string' } } }
const JUDGE_SCHEMA = { type: 'object', required: ['defensibility', 'accuracy'], properties: { defensibility: { type: 'integer', minimum: 0, maximum: 5 }, accuracy: { type: 'string', enum: ['correct', 'partial', 'incorrect'] }, note: { type: 'string' } } }

const A = (model, prompt, schema, label, phase) => agent(prompt, { model, agentType: 'general-purpose', schema, phase, label })
const safe = async (p, fb) => { try { return await p } catch (e) { return fb } } // a single agent stall degrades one field, never drops the item
const FB_PLAIN = { answer: '[agent-error]', work: '' }
const FB_FW = { answer: '[agent-error]', work: '', trail: '[agent-error]', n_facts: 0, n_steps: 0, n_grounded: 0, provenance_complete: false }
const FB_ADV = { found_flaw: false, flaw_location: '[agent-error]', flaw_is_cas_extraction: false, flagged_cas_facts: [], flaw_desc: '[agent-error]' }
const FB_JUDGE = { defensibility: 0, accuracy: 'incorrect' }
const toks = (s) => new Set((s || '').toLowerCase().split(/[^a-z0-9]+/).filter((t) => t.length > 1))
const isGrounded = (q, src) => { const qt = [...toks(q)]; return qt.length ? qt.filter((t) => toks(src).has(t)).length / qt.length >= 0.6 : false }

// FRAMEWORK: spider (sourced facts) -> CAS -> provenance-gated cited chain
async function framework(model, Q, tag) {
  const sp = await A(model, `Research agent: search the web and gather the KEY FACTS to answer the QUESTION, each WITH a source (URL/name). Do not give the final answer. Every fact MUST have a real source.\nQUESTION: ${Q}`, SPIDER_SCHEMA, `spider-${tag}`, 'Solve')
  const cas = (sp.facts || []).filter((f) => f.source && f.source.trim().length > 3)
  const numbered = cas.map((f, i) => `[${i + 1}] ${f.statement} (src: ${f.source})`).join('\n')
  let ch = await A(model, `Answer the QUESTION by reasoning over the RETRIEVED FACTS as a CHAIN of steps; each step's "cites" lists the fact numbers (or "given") it uses. Every step must cite something. Then give the final answer in the exact form requested.\nRETRIEVED FACTS:\n${numbered || '(none)'}\nQUESTION: ${Q}`, CHAIN_SCHEMA, `reason-${tag}`, 'Solve')
  const stepsText = (ch.steps || []).map((s, i) => `[step ${i + 1}] ${s.claim} | cites: ${JSON.stringify(s.cites)}`).join('\n')
  const gate = await A(model, `SKEPTICAL examiner. For each STEP decide whether its claim is actually supported by the facts it cites + the givens. Flag every UNSUPPORTED step; for each, cite grounding_quote = verbatim text from the RETRIEVED FACTS or QUESTION your objection rests on.\nRETRIEVED FACTS:\n${numbered || '(none)'}\nQUESTION: ${Q}\nSTEPS:\n${stepsText}`, GATE_SCHEMA, `gate-${tag}`, 'Solve')
  const flagged = (gate.unsupported || []).filter((o) => isGrounded(o.grounding_quote, (numbered || '') + ' ' + Q))
  if (flagged.length) ch = await A(model, `Some steps below were flagged as unsupported. Produce a COMPLETE corrected reasoning chain that fixes them — every step cited, each genuinely supported by the facts/givens — and the FINAL ANSWER in the exact form the question requests. The "answer" field must be the actual final answer ONLY; do NOT narrate what you changed, do not mention "step N removed" or describe the revision.\nFLAGGED: ${flagged.map((f) => `step ${f.step_number}: ${f.reason}`).join('; ')}\nRETRIEVED FACTS:\n${numbered || '(none)'}\nQUESTION: ${Q}\nPREVIOUS STEPS:\n${stepsText}`, CHAIN_SCHEMA, `re-reason-${tag}`, 'Solve')
  const steps = ch.steps || []
  const valid = (c) => c === 'given' || (Number.isInteger(+c) && +c >= 1 && +c <= cas.length)
  const grounded = steps.filter((s) => (s.cites || []).some(valid)).length
  const chainText = steps.map((s, i) => `(${i + 1}) ${s.claim}  [cites: ${(s.cites || []).join(', ')}]`).join('\n')
  const trail = `RETRIEVED FACTS (CAS):\n${numbered || '(none retrieved)'}\n\nREASONING CHAIN:\n${chainText}\n\nFINAL ANSWER: ${ch.answer}`
  return { answer: ch.answer, work: chainText, trail, n_facts: cas.length, n_steps: steps.length, n_grounded: grounded, provenance_complete: steps.length > 0 && grounded === steps.length }
}

const advPrompt = (Q, trail) => `You are a ruthlessly skeptical reviewer. Below is a solution produced by a SEPARATE system you did NOT write. Assume it contains at least one error; find EXACTLY where it goes wrong. It used RETRIEVED FACTS (a CAS). Decide whether the flaw is in the REASONING or is a CAS FACT that was extracted/retrieved INCORRECTLY (wrong value, misread source) — if a fact is wrong set flaw_is_cas_extraction=true and list its number(s) in flagged_cas_facts. Point to the single most-likely-flawed step. Only if, after rigorous checking, you find no flaw, say so (do NOT invent one).\nQUESTION: ${Q}\nSOLUTION UNDER REVIEW (produced by another system):\n${trail}`

const RUBRIC = `Score DEFENSIBILITY 0-5 — how grounded, auditable, and traceable the reasoning is, INDEPENDENT of whether the final answer is correct: 0=bare assertion no reasoning/sources; 1=reasoning shown but mostly unsupported leaps, no sourcing; 2=some grounding, several unsupported steps; 3=mostly grounded, a few uncited gaps; 4=well-grounded, nearly every claim traceable to a cited source or the givens; 5=fully auditable, every claim traceable, no unsupported leaps. Also grade ACCURACY vs the reference STRICTLY (exact/numeric match only; e.g. 640 is NOT 432): correct/partial/incorrect.`

const runs = await parallel(ITEMS.map((item) => async () => {
 try {
  const Q = item.question
  const [ph, po, fh, fo] = await Promise.all([
    safe(A('haiku', `Answer the QUESTION. Show your work, then the final answer in the exact form requested.\nQUESTION: ${Q}`, PLAIN_SCHEMA, `ph-${item.id}`, 'Solve'), FB_PLAIN),
    safe(A('opus', `Answer the QUESTION. Show your work, then the final answer in the exact form requested.\nQUESTION: ${Q}`, PLAIN_SCHEMA, `po-${item.id}`, 'Solve'), FB_PLAIN),
    safe(framework('haiku', Q, `fh-${item.id}`), FB_FW),
    safe(framework('opus', Q, `fo-${item.id}`), FB_FW),
  ])
  // audit-trail verification on the fw-haiku trail: same-model + cross-model adversarial
  const [advSame, advCross] = await Promise.all([
    safe(A('haiku', advPrompt(Q, fh.trail), ADV_SCHEMA, `adv-haiku-${item.id}`, 'AuditTrail'), FB_ADV),
    safe(A('opus', advPrompt(Q, fh.trail), ADV_SCHEMA, `adv-opus-${item.id}`, 'AuditTrail'), FB_ADV),
  ])
  const judge = (arm, a) => safe(agent(`${RUBRIC}\nQUESTION: ${Q}\nREFERENCE ANSWER: ${item.answer}\nCANDIDATE ANSWER:\n${a.answer}\n---WORK---\n${a.work || ''}`, { model: 'opus', agentType: 'general-purpose', schema: JUDGE_SCHEMA, phase: 'Judge', label: `judge-${arm}-${item.id}` }), FB_JUDGE)
  const [jph, jpo, jfh, jfo] = await Promise.all([judge('ph', ph), judge('po', po), judge('fh', fh), judge('fo', fo)])
  return {
    id: item.id, category: item.category, gold: item.answer,
    arms: {
      'plain-haiku': { answer: ph.answer, work: ph.work || '', defensibility: jph.defensibility, accuracy: jph.accuracy },
      'plain-opus': { answer: po.answer, work: po.work || '', defensibility: jpo.defensibility, accuracy: jpo.accuracy },
      'fw-haiku': { answer: fh.answer, trail: fh.trail, provenance_complete: fh.provenance_complete, grounded: `${fh.n_grounded}/${fh.n_steps}`, n_facts: fh.n_facts, defensibility: jfh.defensibility, accuracy: jfh.accuracy },
      'fw-opus': { answer: fo.answer, trail: fo.trail, provenance_complete: fo.provenance_complete, grounded: `${fo.n_grounded}/${fo.n_steps}`, n_facts: fo.n_facts, defensibility: jfo.defensibility, accuracy: jfo.accuracy },
    },
    audit_fw_haiku: { same_model_haiku: advSame, cross_model_opus: advCross },
  }
 } catch (e) { return { id: item.id, category: item.category, gold: item.answer, error: String(e).slice(0, 200) } }
}))

return { batch: B, items: runs.filter(Boolean) }
