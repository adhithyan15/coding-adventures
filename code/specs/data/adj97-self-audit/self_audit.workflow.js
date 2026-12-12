export const meta = {
  name: 'adj97-self-audit',
  description: 'Does Haiku self-correcting over its own audit trail raise accuracy? After producing the framework answer (spider->CAS->cited chain), ask Haiku to WALK THROUGH ITS OWN CHAIN, check each step (supported by cited facts? arithmetic right? premise justified?), flag suspect steps, REVISE, and iterate until it stops finding errors. 3 arms per item, sharing one Haiku-built CAS: base (no self-audit), self-audit (Haiku reviews+fixes its own trail), opus-audit (Opus reviews+fixes the same Haiku trail = ceiling, isolating whether the error is fixable at all vs a Haiku-insight floor). 6 reasoning-bound items (known errors from ADJ96). Raw answers returned; graded deterministically downstream. Tracks iterations + whether the answer changed (improvement vs regression). No hints; gold never shown to any solver/auditor.',
  phases: [{ title: 'Base' }, { title: 'SelfAudit' }, { title: 'OpusAudit' }],
}

const ITEMS = JSON.parse(process.env.HLE_ITEMS_JSON ?? (() => { throw new Error('HLE_ITEMS_JSON is not set. Item text removed 2026-12 because the source dataset\'s terms do not permit redistribution; re-fetch by ID from the official release to reproduce.') })()) // item text removed; supply externally

const SPIDER_SCHEMA = { type: 'object', required: ['facts'], properties: { facts: { type: 'array', items: { type: 'object', required: ['statement', 'source'], properties: { statement: { type: 'string' }, source: { type: 'string' } } } } } }
const CHAIN_SCHEMA = { type: 'object', required: ['steps', 'answer'], properties: { steps: { type: 'array', items: { type: 'object', required: ['claim', 'cites'], properties: { claim: { type: 'string' }, cites: { type: 'array', items: { type: 'string' } } } } }, answer: { type: 'string' } } }
const REVIEW_SCHEMA = { type: 'object', required: ['any_wrong', 'suspect_steps'], properties: { any_wrong: { type: 'boolean' }, suspect_steps: { type: 'array', items: { type: 'object', required: ['step', 'issue'], properties: { step: { type: 'string' }, issue: { type: 'string' } } } } } }

const A = (model, prompt, schema, label, phase) => agent(prompt, { model, agentType: 'general-purpose', schema, phase, label })
const chainText = (ch) => (ch.steps || []).map((s, i) => `(${i + 1}) ${s.claim}  [cites: ${(s.cites || []).join(', ')}]`).join('\n')

async function buildCAS(Q, tag) {
  const sp = await A('haiku', `Research agent: search the web and gather the KEY FACTS to answer the QUESTION, each WITH a source. Do not give the final answer.\nQUESTION: ${Q}`, SPIDER_SCHEMA, `spider-${tag}`, 'Base')
  const cas = (sp.facts || []).filter((f) => f.source && f.source.trim().length > 3)
  return cas.map((f, i) => `[${i + 1}] ${f.statement} (src: ${f.source})`).join('\n')
}
async function baseReason(Q, numbered, tag) {
  return A('haiku', `Answer the QUESTION by reasoning over the RETRIEVED FACTS as a CHAIN of steps; each step's "cites" lists the fact numbers (or "given") it uses. Every step must cite something. Then give the final answer.\nRETRIEVED FACTS:\n${numbered || '(none)'}\nQUESTION: ${Q}`, CHAIN_SCHEMA, `reason-${tag}`, 'Base')
}
// self/opus audit loop over the model's own trail: review -> revise -> repeat
async function auditFix(model, Q, numbered, baseChain, phase, tag) {
  let ch = baseChain
  let iters = 0, changed = false
  for (let it = 0; it < 3; it++) {
    const rev = await A(model, `Before calling this DONE, DOUBLE-CHECK the reasoning below. Walk through EACH step and verify: is the claim genuinely supported by the facts it cites? Is the arithmetic correct? Is every premise justified (no unsupported leap, no mis-applied formula, no dropped given)? List any steps you now believe are wrong or unjustified. Be honest — it is better to catch an error now.\nRETRIEVED FACTS:\n${numbered || '(none)'}\nQUESTION: ${Q}\nREASONING TO CHECK:\n${chainText(ch)}\nCURRENT ANSWER: ${ch.answer}`, REVIEW_SCHEMA, `review-${phase}-${it}-${tag}`, phase)
    if (!rev.any_wrong || !(rev.suspect_steps || []).length) break
    iters++
    const nc = await A(model, `Your self-check flagged these steps as wrong/unjustified:\n${(rev.suspect_steps || []).map((s) => `- ${s.step}: ${s.issue}`).join('\n')}\nRevise the reasoning to fix them and recompute the FINAL ANSWER. Keep every step cited.\nRETRIEVED FACTS:\n${numbered || '(none)'}\nQUESTION: ${Q}\nPREVIOUS REASONING:\n${chainText(ch)}`, CHAIN_SCHEMA, `revise-${phase}-${it}-${tag}`, phase)
    if ((nc.answer || '') !== (ch.answer || '')) changed = true
    ch = nc
  }
  return { answer: ch.answer, iters, changed }
}

const runs = await parallel(ITEMS.map((item) => async () => {
  const Q = item.question
  const numbered = await buildCAS(Q, item.id)
  const base = await baseReason(Q, numbered, item.id)
  const [self, opus] = await Promise.all([
    auditFix('haiku', Q, numbered, base, 'SelfAudit', item.id),
    auditFix('opus', Q, numbered, base, 'OpusAudit', item.id),
  ])
  return {
    id: item.id, gold: item.answer,
    base_answer: base.answer,
    self_answer: self.answer, self_iters: self.iters, self_changed: self.changed,
    opus_answer: opus.answer, opus_iters: opus.iters, opus_changed: opus.changed,
  }
}))

return { n_items: ITEMS.length, detail: runs.filter(Boolean) }
