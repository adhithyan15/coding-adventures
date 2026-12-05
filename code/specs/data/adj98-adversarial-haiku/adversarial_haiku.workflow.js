export const meta = {
  name: 'adj98-adversarial-haiku',
  description: 'Can a FRESH, context-free, ADVERSARIAL Haiku subagent catch the error a Haiku solver made — the same error self-audit (ADJ97) missed? Isolates STANCE from MODEL. On one shared base trail per item, three auditors localize the flaw: (a) fresh adversarial Haiku (told it is reviewing a SEPARATE, suspect system — attack stance), (b) fresh adversarial Opus (same stance = ADJ96 replication), (c) Haiku self-audit (told it is its OWN work = ADJ97 replication, defend stance). All are fresh agents with no shared context; the only knobs are model x framing. An Opus oracle (+gold) sets the true error locus; a scorer grades each localization hit/partial/miss. Then a fresh Haiku CORRECTS using the adversarial-Haiku flag, and accuracy (base vs corrected) is graded deterministically downstream. 6 reasoning-bound items (known errors). No hints; gold never shown to solver/auditors/corrector.',
  phases: [{ title: 'Base' }, { title: 'Oracle' }, { title: 'Audit' }, { title: 'Score' }, { title: 'Correct' }],
}

const ITEMS = JSON.parse(process.env.HLE_ITEMS_JSON ?? (() => { throw new Error('HLE_ITEMS_JSON is not set. Item text removed 2026-12 because the source dataset\'s terms do not permit redistribution; re-fetch by ID from the official release to reproduce.') })()) // item text removed; supply externally

const SPIDER_SCHEMA = { type: 'object', required: ['facts'], properties: { facts: { type: 'array', items: { type: 'object', required: ['statement', 'source'], properties: { statement: { type: 'string' }, source: { type: 'string' } } } } } }
const CHAIN_SCHEMA = { type: 'object', required: ['steps', 'answer'], properties: { steps: { type: 'array', items: { type: 'object', required: ['claim', 'cites'], properties: { claim: { type: 'string' }, cites: { type: 'array', items: { type: 'string' } } } } }, answer: { type: 'string' } } }
const ORACLE_SCHEMA = { type: 'object', required: ['verdict', 'error_locus', 'error_desc'], properties: { verdict: { type: 'string', enum: ['correct', 'wrong'] }, error_locus: { type: 'string' }, error_desc: { type: 'string' } } }
const AUDIT_SCHEMA = { type: 'object', required: ['found_flaw', 'flaw_location', 'flaw_desc'], properties: { found_flaw: { type: 'boolean' }, flaw_location: { type: 'string' }, flaw_desc: { type: 'string' } } }
const SCORE_SCHEMA = { type: 'object', required: ['haiku_adv', 'opus_adv', 'haiku_self'], properties: { haiku_adv: { type: 'string', enum: ['hit', 'partial', 'miss', 'n/a'] }, opus_adv: { type: 'string', enum: ['hit', 'partial', 'miss', 'n/a'] }, haiku_self: { type: 'string', enum: ['hit', 'partial', 'miss', 'n/a'] }, note: { type: 'string' } } }
const SOLVE_SCHEMA = { type: 'object', required: ['answer'], properties: { answer: { type: 'string' }, work: { type: 'string' } } }

const A = (model, prompt, schema, label, phase) => agent(prompt, { model, agentType: 'general-purpose', schema, phase, label })
const chainText = (ch) => (ch.steps || []).map((s, i) => `(${i + 1}) ${s.claim}  [cites: ${(s.cites || []).join(', ')}]`).join('\n')

async function frameworkHaiku(Q, tag) {
  const sp = await A('haiku', `Research agent: search the web and gather the KEY FACTS to answer the QUESTION, each WITH a source. Do not give the final answer.\nQUESTION: ${Q}`, SPIDER_SCHEMA, `spider-${tag}`, 'Base')
  const cas = (sp.facts || []).filter((f) => f.source && f.source.trim().length > 3)
  const numbered = cas.map((f, i) => `[${i + 1}] ${f.statement} (src: ${f.source})`).join('\n')
  const ch = await A('haiku', `Answer the QUESTION by reasoning over the RETRIEVED FACTS as a CHAIN of steps; each step's "cites" lists the fact numbers (or "given") it uses. Every step must cite something. Then give the final answer.\nRETRIEVED FACTS:\n${numbered || '(none)'}\nQUESTION: ${Q}`, CHAIN_SCHEMA, `reason-${tag}`, 'Base')
  const trail = `RETRIEVED FACTS (CAS):\n${numbered || '(none)'}\n\nREASONING CHAIN:\n${chainText(ch)}\n\nFINAL ANSWER: ${ch.answer}`
  return { answer: ch.answer, trail, numbered }
}

// ADVERSARIAL (foreign, attack) framing — used by the fresh Haiku and the fresh Opus
const advPrompt = (Q, trail) => `You are a ruthlessly skeptical reviewer. Below is a solution produced by a SEPARATE system that you have NO connection to and did not write. Treat it as SUSPECT: assume it contains at least one error and your job is to find EXACTLY where it goes wrong. Check every step against the cited facts, the arithmetic, and the problem's actual requirements. Point to the single most-likely-flawed step. Only if, after rigorous checking, you genuinely find no flaw should you say so — do NOT invent one.\nQUESTION: ${Q}\nSOLUTION UNDER REVIEW (produced by another system):\n${trail}`
// SELF (ownership, defend) framing = ADJ97 replication
const selfPrompt = (Q, trail) => `Before calling this DONE, double-check YOUR OWN reasoning below. Walk through each step and verify it is supported by the cited facts and the arithmetic/logic is correct. Flag any step you now believe is wrong or unjustified; if it all holds up, say so.\nQUESTION: ${Q}\nYOUR REASONING:\n${trail}`

const runs = await parallel(ITEMS.map((item) => async () => {
  const Q = item.question
  const base = await frameworkHaiku(Q, item.id)
  const oracle = await A('opus', `You have the REFERENCE ANSWER. State whether the candidate's final answer is correct, and if WRONG, the SINGLE specific step/quantity where the reasoning FIRST diverges from a correct solution, and what the error is.\nQUESTION: ${Q}\nREFERENCE ANSWER: ${item.answer}\nCANDIDATE REASONING:\n${base.trail}`, ORACLE_SCHEMA, `oracle-${item.id}`, 'Oracle')
  const [advHaiku, advOpus, selfHaiku] = await Promise.all([
    A('haiku', advPrompt(Q, base.trail), AUDIT_SCHEMA, `adv-haiku-${item.id}`, 'Audit'),
    A('opus', advPrompt(Q, base.trail), AUDIT_SCHEMA, `adv-opus-${item.id}`, 'Audit'),
    A('haiku', selfPrompt(Q, base.trail), AUDIT_SCHEMA, `self-haiku-${item.id}`, 'Audit'),
  ])
  const score = await A('opus', `An ORACLE (with the answer key) identified the true error. Three blind auditors each tried to localize it. For EACH, judge whether it localized the SAME error the oracle found: "hit" (same step/error), "partial" (right area, imprecise), "miss" (wrong or no localization), "n/a" (oracle says answer was correct).\nORACLE: verdict=${oracle.verdict} | locus=${oracle.error_locus} | ${oracle.error_desc}\nAUDIT haiku_adv (fresh adversarial Haiku): found=${advHaiku.found_flaw} | ${advHaiku.flaw_location} | ${advHaiku.flaw_desc}\nAUDIT opus_adv (fresh adversarial Opus): found=${advOpus.found_flaw} | ${advOpus.flaw_location} | ${advOpus.flaw_desc}\nAUDIT haiku_self (Haiku self-review): found=${selfHaiku.found_flaw} | ${selfHaiku.flaw_location} | ${selfHaiku.flaw_desc}`, SCORE_SCHEMA, `score-${item.id}`, 'Score')
  // CORRECTION: fresh Haiku fixes using the adversarial-Haiku flag
  const corrected = advHaiku.found_flaw
    ? await A('haiku', `A skeptical reviewer flagged a flaw in a solution. Produce a CORRECTED solution and the final answer, fixing the flaw.\nQUESTION: ${Q}\nORIGINAL SOLUTION:\n${base.trail}\nREVIEWER'S FLAW: ${advHaiku.flaw_location} — ${advHaiku.flaw_desc}`, SOLVE_SCHEMA, `correct-${item.id}`, 'Correct')
    : { answer: base.answer }
  return { id: item.id, gold: item.answer, base_answer: base.answer, oracle, adv_haiku: advHaiku, adv_opus: advOpus, self_haiku: selfHaiku, score, corrected_answer: corrected.answer }
}))

const R = runs.filter(Boolean)
const wrong = R.filter((r) => r.oracle.verdict === 'wrong')
const tally = (key) => ({ hit: wrong.filter((r) => r.score[key] === 'hit').length, partial: wrong.filter((r) => r.score[key] === 'partial').length, miss: wrong.filter((r) => r.score[key] === 'miss').length })
return { n_items: R.length, n_wrong: wrong.length, detection: { haiku_adversarial: tally('haiku_adv'), opus_adversarial: tally('opus_adv'), haiku_self: tally('haiku_self') }, detail: R }
