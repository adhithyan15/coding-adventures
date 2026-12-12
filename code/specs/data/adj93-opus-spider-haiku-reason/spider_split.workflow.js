export const meta = {
  name: 'adj93-opus-spider-haiku-reason',
  description: 'CAS division-of-labor test. Split the open-book framework into SPIDER (search the web + decompose sources into a clean grounded IR = what would be cached in the CAS) and REASONER (reason over that IR only, no new search). Vary who does the spider while Haiku always reasons. 4 arms per item: plain-Haiku (floor, no retrieval); Haiku-spider+Haiku-reason (all-Haiku); Opus-spider+Haiku-reason (THE TEST); Opus-spider+Opus-reason (ceiling). If Opus->Haiku ~ Opus->Opus, the SPIDER is the bottleneck and a cheap model reasoning over a big-model-built IR matches the frontier -- strengthening the CAS case (digest sources once with the big model, reason cheaply many times). 5 ADJ88 Opus-failure items, N samples. Open-book (spider searches); reasoner is instructed to use only the provided IR.',
  phases: [{ title: 'Spider' }, { title: 'Reason' }, { title: 'Grade' }],
}

const SAMPLES = 2
const ITEMS = JSON.parse(process.env.HLE_ITEMS_JSON ?? (() => { throw new Error('HLE_ITEMS_JSON is not set. Item text removed 2026-12 because the source dataset\'s terms do not permit redistribution; re-fetch by ID from the official release to reproduce.') })()) // item text removed; supply externally

const IR_SCHEMA = { type: 'object', required: ['facts'], properties: { facts: { type: 'array', items: { type: 'object', required: ['statement'], properties: { statement: { type: 'string' }, source: { type: 'string' } } } }, retrieved_anything: { type: 'boolean' } } }
const SOLVE_SCHEMA = { type: 'object', required: ['answer'], properties: { answer: { type: 'string' }, work: { type: 'string' } } }
const GRADE_SCHEMA = { type: 'object', required: ['grade'], properties: { grade: { type: 'string', enum: ['correct', 'partial', 'incorrect'] }, note: { type: 'string' } } }

const A = (model, prompt, schema, label, phase) => agent(prompt, { model, agentType: 'general-purpose', schema, phase, label })

const spiderPrompt = (Q) => `You are a RESEARCH / RETRIEVAL agent. Search the web and consult sources to gather the KEY FACTS needed to answer the QUESTION. Extract them into a clean list of grounded fact statements, each with its source (URL or source name). This is the "IR" that a SEPARATE downstream reasoner will use — so be thorough and precise about the facts, definitions, values, and relationships relevant to the question. Do NOT give or guess the final answer; only return the retrieved facts.\nQUESTION: ${Q}`
const reasonPrompt = (Q, ir) => `Using ONLY the RETRIEVED FACTS below, reason to the final answer. Do NOT search for anything new — reason solely over the provided facts plus basic logic/arithmetic. If the facts are insufficient, say so and give your best-supported answer. Show your reasoning, then give the final answer in the exact form requested.\nRETRIEVED FACTS:\n${(ir.facts || []).map((f, i) => `[${i + 1}] ${f.statement}${f.source ? ` (src: ${f.source})` : ''}`).join('\n')}\nQUESTION: ${Q}`

async function spiderReason(spiderModel, reasonModel, Q, tag) {
  const ir = await A(spiderModel, spiderPrompt(Q), IR_SCHEMA, `spider-${tag}`, 'Spider')
  const sol = await A(reasonModel, reasonPrompt(Q, ir), SOLVE_SCHEMA, `reason-${tag}`, 'Reason')
  return { answer: sol.answer, n_facts: (ir.facts || []).length }
}

const ARMS = [
  { key: 'plain_haiku', kind: 'plain', model: 'haiku' },
  { key: 'haiku_haiku', kind: 'split', spider: 'haiku', reason: 'haiku' },
  { key: 'opus_haiku', kind: 'split', spider: 'opus', reason: 'haiku' },
  { key: 'opus_opus', kind: 'split', spider: 'opus', reason: 'opus' },
]

const pairs = []
for (const item of ITEMS) for (let s = 1; s <= SAMPLES; s++) pairs.push({ item, s })
const runs = await parallel(pairs.map(({ item, s }) => async () => {
  const tag = `${item.id}#${s}`
  const out = { id: item.id, s }
  for (const arm of ARMS) {
    if (arm.kind === 'plain') {
      const sol = await A(arm.model, `Solve this and give the final answer in the exact form requested. Show your work.\nQUESTION: ${item.question}`, SOLVE_SCHEMA, `${arm.key}-${tag}`, 'Reason')
      out[arm.key] = { answer: sol.answer, n_facts: 0 }
    } else {
      out[arm.key] = await spiderReason(arm.spider, arm.reason, item.question, `${arm.key}-${tag}`)
    }
  }
  return out
}))

const byId = (id) => ITEMS.find((x) => x.id === id)
const gradeOf = (id, ans, label) => agent(`Grade for correctness vs the reference. correct/partial/incorrect.\nPROBLEM: ${byId(id).question}\nREFERENCE: ${byId(id).answer}\nANSWER: ${ans}`, { model: 'opus', agentType: 'general-purpose', schema: GRADE_SCHEMA, phase: 'Grade', label })
const graded = await parallel(runs.filter(Boolean).map((r) => async () => {
  const row = { id: r.id, s: r.s }
  for (const arm of ARMS) {
    const g = await gradeOf(r.id, r[arm.key].answer, `g-${arm.key}-${r.id}#${r.s}`)
    row[arm.key] = { answer: r[arm.key].answer, n_facts: r[arm.key].n_facts, grade: g.grade }
  }
  return row
}))

const scorecard = ITEMS.map((item) => {
  const rows = graded.filter((g) => g.id === item.id)
  const cc = (k) => rows.filter((g) => g[k].grade === 'correct').length
  const o = { id: item.id, gold: item.answer, n: rows.length }
  for (const arm of ARMS) o[arm.key] = cc(arm.key)
  return o
})
const totals = {}
for (const arm of ARMS) totals[arm.key] = scorecard.reduce((a, s) => a + s[arm.key], 0)
return { samples: SAMPLES, total_items: ITEMS.length, totals, scorecard, detail: graded }
