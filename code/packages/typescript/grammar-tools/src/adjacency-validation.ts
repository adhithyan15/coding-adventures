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
