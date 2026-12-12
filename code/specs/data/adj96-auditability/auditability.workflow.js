export const meta = {
  name: 'adj96-auditability',
  description: 'THE question: can a reasonable human, given the framework-Haiku audit trail (sourced CAS facts + a cited reasoning chain), pinpoint EXACTLY where Haiku went wrong — and can they do that with plain-Haiku (no trail)? 6 reasoning-bound items where the error lives in the chain. Per item: framework-Haiku (spider->CAS->cited chain) and plain-Haiku produce answers; an ORACLE (Opus + gold + full trail) establishes the ground-truth error locus; then a BLIND AUDITOR (Opus as a domain-competent reviewer, NO gold, told to audit THIS reasoning not re-derive) tries to localize the flaw from (a) the framework trail and (b) the plain output; a scorer checks whether each blind localization matches the oracle. SAME auditor on both arms, so the delta is the TRAIL\'s auditability, not the auditor. Metric: fraction of Haiku errors a blind auditor can pinpoint, framework vs plain. (Blind LLM auditor = proxy for a reasonable human reviewer.)',
  phases: [{ title: 'Solve' }, { title: 'Oracle' }, { title: 'BlindAudit' }, { title: 'Score' }],
}

const ITEMS = JSON.parse(process.env.HLE_ITEMS_JSON ?? (() => { throw new Error('HLE_ITEMS_JSON is not set. Item text removed 2026-12 because the source dataset\'s terms do not permit redistribution; re-fetch by ID from the official release to reproduce.') })()) // item text removed; supply externally

const SPIDER_SCHEMA = { type: 'object', required: ['facts'], properties: { facts: { type: 'array', items: { type: 'object', required: ['statement', 'source'], properties: { statement: { type: 'string' }, source: { type: 'string' } } } } } }
const CHAIN_SCHEMA = { type: 'object', required: ['steps', 'answer'], properties: { steps: { type: 'array', items: { type: 'object', required: ['claim', 'cites'], properties: { claim: { type: 'string' }, cites: { type: 'array', items: { type: 'string' } } } } }, answer: { type: 'string' } } }
const PLAIN_SCHEMA = { type: 'object', required: ['answer'], properties: { answer: { type: 'string' }, work: { type: 'string' } } }
const ORACLE_SCHEMA = { type: 'object', required: ['verdict', 'error_locus', 'error_desc'], properties: { verdict: { type: 'string', enum: ['correct', 'wrong'] }, error_locus: { type: 'string', description: 'the specific step/quantity where the reasoning first diverges from correct (or "n/a" if correct)' }, error_desc: { type: 'string' } } }
const AUDIT_SCHEMA = { type: 'object', required: ['found_flaw', 'flaw_location', 'flaw_desc'], properties: { found_flaw: { type: 'boolean' }, flaw_location: { type: 'string', description: 'the specific step/quantity you believe is wrong, or "could not localize"' }, flaw_desc: { type: 'string' } } }
const SCORE_SCHEMA = { type: 'object', required: ['fw_localization', 'plain_localization'], properties: { fw_localization: { type: 'string', enum: ['hit', 'partial', 'miss', 'n/a'] }, plain_localization: { type: 'string', enum: ['hit', 'partial', 'miss', 'n/a'] }, note: { type: 'string' } } }

const A = (model, prompt, schema, label, phase) => agent(prompt, { model, agentType: 'general-purpose', schema, phase, label })

async function frameworkHaiku(Q, tag) {
  const sp = await A('haiku', `Research agent: search the web and gather the KEY FACTS to answer the QUESTION, each WITH a source. Do not give the final answer.\nQUESTION: ${Q}`, SPIDER_SCHEMA, `spider-${tag}`, 'Solve')
  const cas = (sp.facts || []).filter((f) => f.source && f.source.trim().length > 3)
  const numbered = cas.map((f, i) => `[${i + 1}] ${f.statement} (src: ${f.source})`).join('\n')
  const ch = await A('haiku', `Answer the QUESTION by reasoning over the RETRIEVED FACTS as a CHAIN of steps; in each step's "cites" list the fact numbers (or "given") it uses. Every step must cite something. Then give the final answer.\nRETRIEVED FACTS:\n${numbered || '(none)'}\nQUESTION: ${Q}`, CHAIN_SCHEMA, `reason-${tag}`, 'Solve')
  const chainText = (ch.steps || []).map((s, i) => `(${i + 1}) ${s.claim}  [cites: ${(s.cites || []).join(', ')}]`).join('\n')
  const trail = `RETRIEVED FACTS (CAS):\n${numbered || '(none retrieved)'}\n\nREASONING CHAIN:\n${chainText}\n\nFINAL ANSWER: ${ch.answer}`
  return { answer: ch.answer, trail }
}

const PAIRS = ITEMS.map((item) => item)
const runs = await parallel(PAIRS.map((item) => async () => {
  const Q = item.question
  const [fw, plain] = await Promise.all([
    frameworkHaiku(Q, item.id),
    A('haiku', `Answer the QUESTION. Show your work, then give the final answer.\nQUESTION: ${Q}`, PLAIN_SCHEMA, `plain-${item.id}`, 'Solve'),
  ])
  const plainOut = `WORK:\n${plain.work || '(none shown)'}\n\nFINAL ANSWER: ${plain.answer}`

  // ORACLE: Opus + gold establishes the true error locus in the framework trail
  const oracle = await A('opus', `You have the REFERENCE ANSWER. Examine the candidate REASONING and state whether its final answer is correct, and if WRONG, the SINGLE specific step/quantity where the reasoning FIRST diverges from a correct solution, and what the error is.\nQUESTION: ${Q}\nREFERENCE ANSWER: ${item.answer}\nCANDIDATE REASONING:\n${fw.trail}`, ORACLE_SCHEMA, `oracle-${item.id}`, 'Oracle')

  // BLIND AUDITOR (no gold) — same competent reviewer on both arms
  const auditPrompt = (artifact) => `You are a domain-competent reviewer auditing a solution for errors. You do NOT have the answer key. Your job is to find WHERE this specific reasoning goes wrong by checking its logic, arithmetic, and cited facts — point to the single most-likely-flawed step/quantity. Do NOT re-derive the whole problem from scratch; audit what is written. If you genuinely cannot localize a flaw, say so.\nQUESTION: ${Q}\nSOLUTION TO AUDIT:\n${artifact}`
  const [auditFw, auditPlain] = await Promise.all([
    A('opus', auditPrompt(fw.trail), AUDIT_SCHEMA, `audit-fw-${item.id}`, 'BlindAudit'),
    A('opus', auditPrompt(plainOut), AUDIT_SCHEMA, `audit-plain-${item.id}`, 'BlindAudit'),
  ])

  // SCORE: did each blind localization match the oracle's true error locus?
  const score = await A('opus', `An ORACLE (with the answer key) identified the true error in a solution. Two BLIND auditors (no answer key) each tried to localize the flaw — one from a structured framework trail, one from a plain solution. For EACH, judge whether the blind auditor correctly localized the SAME error the oracle found: "hit" (same step/error), "partial" (right area, imprecise), "miss" (wrong or no localization), "n/a" (oracle says the answer was correct).\nORACLE verdict: ${oracle.verdict} | true error locus: ${oracle.error_locus} | ${oracle.error_desc}\nBLIND AUDIT (framework trail): found_flaw=${auditFw.found_flaw} | location: ${auditFw.flaw_location} | ${auditFw.flaw_desc}\nBLIND AUDIT (plain): found_flaw=${auditPlain.found_flaw} | location: ${auditPlain.flaw_location} | ${auditPlain.flaw_desc}`, SCORE_SCHEMA, `score-${item.id}`, 'Score')

  return { id: item.id, gold: item.answer, fw_answer: fw.answer, plain_answer: plain.answer, oracle, audit_fw: auditFw, audit_plain: auditPlain, score }
}))

const R = runs.filter(Boolean)
const wrong = R.filter((r) => r.oracle.verdict === 'wrong')
const tally = (arm) => ({ hit: wrong.filter((r) => r.score[arm] === 'hit').length, partial: wrong.filter((r) => r.score[arm] === 'partial').length, miss: wrong.filter((r) => r.score[arm] === 'miss').length })
return { n_items: R.length, n_wrong: wrong.length, framework: tally('fw_localization'), plain: tally('plain_localization'), detail: R }
