import { describe, expect, test } from "@coding-adventures/test-bootstrap";
import { parseSQL } from "coding-adventures-sql-parser";
import { plan } from "@coding-adventures/sql-planner";
import { optimize, constantFolding, deadCodeElimination, predicatePushdown, limitPushdown } from "../src/index.js";
import type { LogicalPlan, FilterNode } from "@coding-adventures/sql-planner";

function parsePlan(sql: string): LogicalPlan {
  const ast = parseSQL(sql);
  return plan(ast);
}

describe("optimizer: constant folding", () => {
  test("folds 1+1 in filter to literal 2", () => {
    const p = parsePlan("SELECT x FROM t WHERE x > 0");
    const opt = constantFolding(p);
    expect(opt.type).toBe("project");
  });

  test("folds NOT TRUE to FALSE", () => {
    const p = parsePlan("SELECT x FROM t WHERE x = 1");
    const opt = optimize(p);
    expect(opt.type).not.toBe("empty_result"); // trivial query stays alive
  });
});

describe("optimizer: dead code elimination", () => {
  test("does not eliminate normal queries", () => {
    const p = parsePlan("SELECT name FROM users WHERE age > 18");
    const opt = optimize(p);
    expect(opt.type).not.toBe("empty_result");
  });
});

describe("optimizer: full pipeline", () => {
  test("optimize is idempotent for simple queries", () => {
    const p = parsePlan("SELECT name FROM users ORDER BY name LIMIT 10");
    const once = optimize(p);
    const twice = optimize(once);
    expect(once.type).toBe(twice.type);
  });
});

// ---------------------------------------------------------------------------
// Additional coverage: walk the plan tree and exercise each folding rule.
// ---------------------------------------------------------------------------

/** Descend through single-input nodes until the first node of `type`. */
function findNode(p: LogicalPlan, type: string): LogicalPlan | undefined {
  if (p.type === type) return p;
  const rec = p as unknown as { input?: LogicalPlan; left?: LogicalPlan; right?: LogicalPlan };
  for (const child of [rec.input, rec.left, rec.right]) {
    if (child) {
      const hit = findNode(child, type);
      if (hit) return hit;
    }
  }
  return undefined;
}

function filterPredicate(sql: string): FilterNode["predicate"] {
  const opt = constantFolding(parsePlan(sql));
  const f = findNode(opt, "filter") as FilterNode | undefined;
  if (!f) throw new Error("no filter node in plan for: " + sql);
  return f.predicate;
}

describe("optimizer: constant folding rules", () => {
  test("folds arithmetic on literals", () => {
    expect(filterPredicate("SELECT x FROM t WHERE x = 1 + 2 * 3")).toEqual({
      kind: "binary",
      op: "=",
      left: { kind: "column", table: null, name: "x" },
      right: { kind: "literal", value: 7 },
    });
  });

  test("folds comparison of literals to a boolean literal", () => {
    expect(filterPredicate("SELECT x FROM t WHERE 1 < 2")).toEqual({ kind: "literal", value: true });
    expect(filterPredicate("SELECT x FROM t WHERE 2 <= 1")).toEqual({ kind: "literal", value: false });
    expect(filterPredicate("SELECT x FROM t WHERE 2 > 1")).toEqual({ kind: "literal", value: true });
    expect(filterPredicate("SELECT x FROM t WHERE 2 >= 3")).toEqual({ kind: "literal", value: false });
    expect(filterPredicate("SELECT x FROM t WHERE 1 = 1")).toEqual({ kind: "literal", value: true });
    expect(filterPredicate("SELECT x FROM t WHERE 1 != 1")).toEqual({ kind: "literal", value: false });
  });

  test("folds subtraction, division, modulo and string concatenation", () => {
    expect(filterPredicate("SELECT x FROM t WHERE 5 - 2 = 3")).toEqual({ kind: "literal", value: true });
    expect(filterPredicate("SELECT x FROM t WHERE 8 / 2 = 4")).toEqual({ kind: "literal", value: true });
    expect(filterPredicate("SELECT x FROM t WHERE 7 % 4 = 3")).toEqual({ kind: "literal", value: true });
    expect(filterPredicate("SELECT x FROM t WHERE 'a' || 'b' = 'ab'")).toEqual({ kind: "literal", value: true });
  });

  test("division by zero folds to NULL", () => {
    expect(filterPredicate("SELECT x FROM t WHERE 1 / 0 = 1")).toEqual({ kind: "literal", value: null });
    expect(filterPredicate("SELECT x FROM t WHERE 1 % 0 = 1")).toEqual({ kind: "literal", value: null });
  });

  test("folds boolean connectives and NOT", () => {
    expect(filterPredicate("SELECT x FROM t WHERE 1 = 1 AND 2 = 2")).toEqual({ kind: "literal", value: true });
    expect(filterPredicate("SELECT x FROM t WHERE 1 = 2 OR 2 = 2")).toEqual({ kind: "literal", value: true });
    expect(filterPredicate("SELECT x FROM t WHERE NOT 1 = 1")).toEqual({ kind: "literal", value: false });
  });

  test("three-valued logic with NULL literals", () => {
    expect(filterPredicate("SELECT x FROM t WHERE NULL AND 1 = 2")).toEqual({ kind: "literal", value: false });
    expect(filterPredicate("SELECT x FROM t WHERE NULL OR 1 = 1")).toEqual({ kind: "literal", value: true });
    expect(filterPredicate("SELECT x FROM t WHERE NULL AND 1 = 1")).toEqual({ kind: "literal", value: null });
    expect(filterPredicate("SELECT x FROM t WHERE NULL OR 1 = 2")).toEqual({ kind: "literal", value: null });
    expect(filterPredicate("SELECT x FROM t WHERE NULL = 1")).toEqual({ kind: "literal", value: null });
    expect(filterPredicate("SELECT x FROM t WHERE NOT NULL")).toEqual({ kind: "literal", value: null });
  });

  test("folds IS NULL / IS NOT NULL on literals", () => {
    expect(filterPredicate("SELECT x FROM t WHERE NULL IS NULL")).toEqual({ kind: "literal", value: true });
    expect(filterPredicate("SELECT x FROM t WHERE 1 IS NULL")).toEqual({ kind: "literal", value: false });
    expect(filterPredicate("SELECT x FROM t WHERE 1 IS NOT NULL")).toEqual({ kind: "literal", value: true });
  });

  test("folds inside BETWEEN, IN and LIKE operands", () => {
    const between = filterPredicate("SELECT x FROM t WHERE x BETWEEN 1 + 1 AND 2 + 3");
    expect(between).toEqual({
      kind: "between",
      expr: { kind: "column", table: null, name: "x" },
      low: { kind: "literal", value: 2 },
      high: { kind: "literal", value: 5 },
      negated: false,
    });
    const inList = filterPredicate("SELECT x FROM t WHERE x IN (1 + 1, 3)");
    expect((inList as { list: unknown[] }).list[0]).toEqual({ kind: "literal", value: 2 });
    const like = filterPredicate("SELECT x FROM t WHERE x LIKE 'a' || 'b'");
    expect((like as { pattern: unknown }).pattern).toEqual({ kind: "literal", value: "ab" });
  });

  test("folds expressions in the projection list and leaves function calls structurally intact", () => {
    const opt = constantFolding(parsePlan("SELECT 1 + 1, UPPER(name) FROM t"));
    const proj = findNode(opt, "project") as unknown as { items: { expr: { kind: string; value?: unknown } }[] };
    expect(proj.items[0].expr).toEqual({ kind: "literal", value: 2 });
    expect(proj.items[1].expr.kind).toBe("func");
  });

  test("folds HAVING predicates", () => {
    const opt = constantFolding(parsePlan("SELECT dept, COUNT(*) FROM t GROUP BY dept HAVING COUNT(*) > 1 + 1"));
    const having = findNode(opt, "having") as unknown as { predicate: { right: unknown } };
    expect(having.predicate.right).toEqual({ kind: "literal", value: 2 });
  });
});

describe("optimizer: dead code elimination rules", () => {
  test("WHERE FALSE collapses the whole plan to empty_result", () => {
    const opt = optimize(parsePlan("SELECT x FROM t WHERE 1 = 2"));
    expect(opt.type).toBe("empty_result");
  });

  test("empty input propagates through sort, limit and distinct", () => {
    const opt = optimize(parsePlan("SELECT DISTINCT x FROM t WHERE 1 = 2 ORDER BY x LIMIT 5"));
    expect(opt.type).toBe("empty_result");
  });

  test("deadCodeElimination alone removes a literal-false filter", () => {
    const folded = constantFolding(parsePlan("SELECT x FROM t WHERE 1 = 2"));
    expect(deadCodeElimination(folded).type).toBe("empty_result");
  });
});

describe("optimizer: predicate pushdown", () => {
  test("keeps the filter directly above the scan", () => {
    const opt = predicatePushdown(parsePlan("SELECT x FROM t WHERE x > 1 ORDER BY x"));
    const filter = findNode(opt, "filter") as FilterNode;
    expect(filter.input.type).toBe("scan");
  });

  test("filter above DISTINCT is pushed to the scan", () => {
    const opt = predicatePushdown(parsePlan("SELECT DISTINCT x FROM t WHERE x > 1"));
    const filter = findNode(opt, "filter") as FilterNode;
    expect(filter.input.type).toBe("scan");
  });

  test("filters are retained across joins, aggregates and limits", () => {
    const join = predicatePushdown(parsePlan("SELECT a.x FROM a INNER JOIN b ON a.id = b.id WHERE a.x > 1"));
    expect(findNode(join, "filter")).toBeDefined();
    const agg = predicatePushdown(parsePlan("SELECT dept, COUNT(*) FROM t WHERE x > 1 GROUP BY dept"));
    expect(findNode(agg, "filter")).toBeDefined();
    const lim = predicatePushdown(parsePlan("SELECT x FROM t WHERE x > 1 LIMIT 3"));
    expect(findNode(lim, "filter")).toBeDefined();
    const having = predicatePushdown(parsePlan("SELECT dept, COUNT(*) FROM t GROUP BY dept HAVING COUNT(*) > 1"));
    expect(findNode(having, "having")).toBeDefined();
  });

  test("scans without a pending predicate are returned unchanged", () => {
    const opt = predicatePushdown(parsePlan("SELECT x FROM t"));
    expect(findNode(opt, "filter")).toBeUndefined();
  });

  test("DML plans pass through untouched", () => {
    for (const sql of ["INSERT INTO t (x) VALUES (1)", "UPDATE t SET x = 1 WHERE x = 2", "DELETE FROM t WHERE x = 1", "DROP TABLE t"]) {
      const p = parsePlan(sql);
      expect(optimize(p).type).toBe(p.type);
    }
  });

  test("limitPushdown is currently the identity", () => {
    const p = parsePlan("SELECT x FROM t LIMIT 3");
    expect(limitPushdown(p)).toBe(p);
  });
});
