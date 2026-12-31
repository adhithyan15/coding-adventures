import type { GrammarElement, GrammarRule, ParserGrammar } from "./parser-grammar.js";

interface Facts {
  readonly nullable: boolean;
  readonly adjacency: boolean;
}

const NO_FACTS: Facts = { nullable: false, adjacency: false };

function children(element: GrammarElement): readonly GrammarElement[] {
  switch (element.type) {
    case "sequence":
      return element.elements;
    case "alternation":
      return element.choices;
    case "repetition":
    case "one_or_more":
    case "optional":
    case "group":
    case "positive_lookahead":
    case "negative_lookahead":
      return [element.element];
    case "separated_repetition":
      return [element.element, element.separator];
    default:
      return [];
  }
}

function* nodes(root: GrammarElement): IterableIterator<GrammarElement> {
  const pending = [root];
  while (pending.length > 0) {
    const node = pending.pop()!;
    yield node;
    for (const child of children(node)) pending.push(child);
  }
}

function hasLocalPredicate(rule: GrammarRule): boolean {
  for (const node of nodes(rule.body)) {
    if (node.type === "adjacency_predicate") return true;
  }
  return false;
}

function facts(element: GrammarElement, rules: ReadonlyMap<string, Facts>): Facts {
  if (element.type === "rule_reference") return rules.get(element.name) ?? NO_FACTS;
  if (element.type === "adjacency_predicate") return { nullable: true, adjacency: true };

  const parts = children(element).map((child) => facts(child, rules));
  const adjacency = parts.some((part) => part.adjacency);
  switch (element.type) {
    case "sequence":
      return { nullable: parts.every((part) => part.nullable), adjacency };
    case "alternation":
      return { nullable: parts.some((part) => part.nullable), adjacency };
    case "one_or_more":
    case "group":
      return parts[0];
    case "optional":
    case "repetition":
    case "positive_lookahead":
    case "negative_lookahead":
      return { nullable: true, adjacency };
    case "separated_repetition":
      return { nullable: !element.atLeastOne || parts[0].nullable, adjacency };
    default:
      return NO_FACTS;
  }
}

/**
 * Find the least fixpoint. Each rule can gain two facts, and a change
 * reschedules only the rules that reference it. A reference cycle alone
 * therefore never invents an empty match or a predicate.
 */
function ruleFacts(grammar: ParserGrammar): ReadonlyMap<string, Facts> {
  const rules = new Map(grammar.rules.map((rule) => [rule.name, rule]));
  const callers = new Map<string, Set<string>>();
  for (const rule of rules.values()) {
    for (const node of nodes(rule.body)) {
      if (node.type !== "rule_reference") continue;
      let names = callers.get(node.name);
      if (names === undefined) {
        names = new Set();
        callers.set(node.name, names);
      }
      names.add(rule.name);
    }
  }

  const allFacts = new Map<string, Facts>();
  const pending = [...rules.keys()];
  const scheduled = new Set(pending);
  while (pending.length > 0) {
    const name = pending.pop()!;
    scheduled.delete(name);
    const before = allFacts.get(name) ?? NO_FACTS;
    const after = facts(rules.get(name)!.body, allFacts);
    if (after.nullable === before.nullable && after.adjacency === before.adjacency) continue;
    allFacts.set(name, after);
    for (const caller of callers.get(name) ?? []) {
      if (scheduled.has(caller)) continue;
      scheduled.add(caller);
      pending.push(caller);
    }
  }
  return allFacts;
}

export function validateAdjacencyRepetitions(grammar: ParserGrammar): string[] {
  // Existing grammars keep their current validation results.
  if (!grammar.rules.some(hasLocalPredicate)) return [];
  const rules = ruleFacts(grammar);
  const issues: string[] = [];
  for (const rule of grammar.rules) {
    for (const node of nodes(rule.body)) {
      if (node.type !== "repetition" && node.type !== "one_or_more" && node.type !== "separated_repetition") continue;
      const body = facts(node.element, rules);
      const separator = node.type === "separated_repetition"
        ? facts(node.separator, rules)
        : { nullable: true, adjacency: false };
      if (!body.nullable || !separator.nullable || (!body.adjacency && !separator.adjacency)) continue;
      issues.push(`Line ${rule.lineNumber}: Rule '${rule.name}' has a nullable repetition containing a token-adjacency predicate`);
      break;
    }
  }
  return issues;
}

/** A sequence can call its next child at the same input offset only if every
 * child before it can succeed at that offset. Predicate bodies also start at
 * the current offset, even though their speculative token reads are hidden
 * from the enclosing sequence. */
function callsBeforeToken(
  root: GrammarElement,
  rules: ReadonlyMap<string, Facts>,
): ReadonlySet<string> {
  const pending = [root];
  const calls = new Set<string>();
  while (pending.length > 0) {
    const node = pending.pop()!;
    switch (node.type) {
      case "rule_reference":
        calls.add(node.name);
        break;
      case "sequence":
        for (const child of node.elements) {
          pending.push(child);
          if (!facts(child, rules).nullable) break;
        }
        break;
      case "separated_repetition":
        pending.push(node.element);
        if (facts(node.element, rules).nullable) pending.push(node.separator);
        break;
      default:
        for (const child of children(node)) pending.push(child);
    }
  }
  return calls;
}

/** The explicit depth-first stack supplies the rule names along a cycle
 * when an edge points to an active rule. */
function sameOffsetCycle(graph: ReadonlyMap<string, ReadonlySet<string>>): string[] | undefined {
  const done = new Set<string>();
  for (const start of graph.keys()) {
    if (done.has(start)) continue;
    const stack = [{ name: start, children: graph.get(start)!.values() }];
    const active = new Map([[start, 0]]);
    while (stack.length > 0) {
      const frame = stack.at(-1)!;
      const next = frame.children.next();
      if (next.done) {
        done.add(frame.name);
        active.delete(frame.name);
        stack.pop();
        continue;
      }
      const repeated = active.get(next.value);
      if (repeated !== undefined) {
        return [...stack.slice(repeated).map((step) => step.name), next.value];
      }
      const edges = graph.get(next.value);
      if (edges !== undefined && !done.has(next.value)) {
        active.set(next.value, stack.length);
        stack.push({ name: next.value, children: edges.values() });
      }
    }
  }
  return undefined;
}

export function validateParserProgress(grammar: ParserGrammar): string[] {
  const start = grammar.rules[0];
  if (start === undefined) return ["Parser progress check requires a start rule"];

  const byName = new Map(grammar.rules.map((rule) => [rule.name, rule]));
  const reachable = new Set([start.name]);
  for (const name of reachable) {
    const rule = byName.get(name)!;
    for (const node of nodes(rule.body)) {
      if (node.type === "rule_reference" && byName.has(node.name)) reachable.add(node.name);
    }
  }

  const rules = ruleFacts(grammar);
  const edges = new Map<string, ReadonlySet<string>>();
  const issues: string[] = [];
  for (const rule of grammar.rules) {
    if (!reachable.has(rule.name)) continue;
    edges.set(rule.name, callsBeforeToken(rule.body, rules));
    for (const node of nodes(rule.body)) {
      if (node.type !== "repetition" && node.type !== "one_or_more" && node.type !== "separated_repetition") continue;
      if (!facts(node.element, rules).nullable) continue;
      if (node.type === "separated_repetition" && !facts(node.separator, rules).nullable) continue;
      issues.push(`Line ${rule.lineNumber}: Rule '${rule.name}' can repeat without consuming a token`);
      break;
    }
  }

  const cycle = sameOffsetCycle(edges);
  if (cycle !== undefined) {
    issues.push("Rules can recurse at the same token offset: " + cycle.join(" -> "));
  }
  return issues;
}
