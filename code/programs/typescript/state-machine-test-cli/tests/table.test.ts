/**
 * Control machines (spec F01 "Table Runtime"): the TypeScript half of
 * "one definition, two runtimes". The definition and the expected vectors are
 * the files the Rust package generates and checks.
 */
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import {
  TableRun,
  check,
  checkBindings,
  definitionFromStatesJson,
  diagramIsCurrent,
  vectorsJson,
} from "@coding-adventures/state-machine/src/table.js";

const fixture = (name: string) =>
  readFileSync(
    new URL(
      `../../../../packages/rust/state-machine-source-compiler/tests/fixtures/${name}`,
      import.meta.url,
    ),
    "utf8",
  ).replaceAll("\r\n", "\n");

const source = fixture("lease.states.json");
const lease = definitionFromStatesJson(source);

/** The committed definition with one edit made to its parsed JSON. */
function altered(edit: (json: any) => void) {
  const json = JSON.parse(source);
  edit(json);
  return definitionFromStatesJson(JSON.stringify(json));
}

const kinds = (definition: typeof lease) =>
  check(definition).map((f) => `${f.kind}:${f.at}`);

test("vectors equal the file the Rust table produced", () => {
  assert.equal(vectorsJson(lease), fixture("lease.vectors.json"));
});

test("a different definition does not reproduce the vectors", () => {
  const changed = altered((j) => {
    j.transitions.find((t: any) => t.guard === "token_is_current").to = "ready";
  });
  assert.notEqual(vectorsJson(changed), fixture("lease.vectors.json"));
});

test("a run follows guards, keeps a bounded trace and resumes", () => {
  const run = new TableRun(lease);
  run.setTraceLimit(2);
  run.step("claim", () => assert.fail("no guard here"));
  const stale = run.step("ack", () => false);
  assert.deepEqual(stale.ok && stale.step.effects, ["report_stale"]);
  run.step("ack", () => true);
  assert.equal(run.isFinal, true);
  assert.equal(run.trace.length, 2);
  assert.deepEqual(run.step("ack", () => true), { ok: false, error: "refused" });
  run.setCurrentState("ready");
  run.setTraceLimit(0);
  run.step("claim", () => true);
  assert.equal(run.trace.length, 0);
  assert.equal(new TableRun(lease, "leased").state, "leased");
  assert.throws(() => new TableRun(lease, "nowhere"), /unknown state/);
});

test("blocked and unlisted are told apart", () => {
  const holes = altered((j) => {
    j.refusals = [];
    j.transitions = j.transitions.filter(
      (t: any) => !(t.from === "leased" && t.guard === undefined),
    );
  });
  const run = new TableRun(holes, "leased");
  assert.deepEqual(run.step("ack", () => false), { ok: false, error: "blocked" });
  assert.deepEqual(run.step("claim", () => true), { ok: false, error: "unlisted" });
});

test("checks 1 to 3 reject their negative controls", () => {
  assert.deepEqual(kinds(lease), []);
  const leftOut = altered((j) => {
    j.refusals = j.refusals.filter(
      (r: any) => !(r.from === "ready" && r.on === "ack"),
    );
  });
  assert.deepEqual(kinds(leftOut), ["unhandled-pair:ready ack"]);
  const orphan = altered((j) => {
    j.transitions.find((t: any) => t.to === "dead-lettered").to = "ready";
  });
  assert.deepEqual(kinds(orphan), ["unreachable:dead-lettered"]);
  const messy = altered((j) => {
    j.guards.push({ id: "spare" });
    j.states.find((s: any) => s.id === "acked").final = false;
    j.refusals.push({ from: "ready", on: "claim" });
    j.transitions.find((t: any) => t.from === "leased" && t.on === "expire" && t.guard === undefined).guard = "token_is_current";
    const claim = j.transitions.find((t: any) => t.on === "claim");
    claim.guard = "attempts_left";
    j.transitions.push({ from: "leased", on: "ack", to: "acked" });
  });
  // The reader refuses such an action, so build it by hand.
  const unnamed = {
    ...messy,
    transitions: messy.transitions.map((t) =>
      t.on === "claim" ? { ...t, actions: ["issue(1)"] } : t,
    ),
  };
  for (const expected of [
    "unused-guard:spare",
    "no-path-to-final:acked",
    "refused-and-handled:ready claim",
    "guarded-without-fallback:leased expire",
    "shadowed-transition:leased ack",
    "bad-name:issue(1)",
  ]) {
    assert.ok(kinds(unnamed).includes(expected), expected);
  }
});

test("check 3: bindings are exactly the names used", () => {
  const f = () => true;
  const guards = { attempts_left: f, token_is_current: f };
  const effects = { issue_token: f, report_stale: f, requeue: f, dead_letter: f };
  checkBindings(lease, { guards, effects });
  assert.throws(
    () => checkBindings(lease, { guards: { attempts_left: f }, effects }),
    /no function for guard/,
  );
  assert.throws(
    () => checkBindings(lease, { guards, effects: { ...effects, extra: f } }),
    /unused effect/,
  );
});

test("check 4: the Rust diagram is the TypeScript diagram", () => {
  const document = fixture("lease.diagram.md");
  assert.equal(diagramIsCurrent(document, lease), true);
  assert.equal(diagramIsCurrent("nothing", lease), false);
});

test("the reader refuses malformed definitions", () => {
  const bad: [(j: any) => void, RegExp][] = [
    [(j) => (j.format = "x"), /format/],
    [(j) => (j.kind = "dfa"), /kind/],
    [(j) => delete j.profile, /profile/],
    [(j) => (j.extra = 1), /unknown field/],
    [(j) => (j.states = {}), /array/],
    [(j) => (j.states = [1]), /object/],
    [(j) => (j.name = ""), /non-empty/],
    [(j) => (j.states[0].final = "yes"), /boolean/],
    [(j) => j.alphabet.push("ack"), /duplicate/],
    [(j) => (j.initial = "acked"), /flagged/],
    [(j) => (j.transitions[0].guard = "nobody"), /unknown "nobody"/],
    [(j) => j.refusals.push(j.refusals[0]), /duplicate/],
  ];
  for (const [edit, message] of bad) {
    assert.throws(() => altered(edit), message);
  }
});
