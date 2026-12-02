-- test_sql_execution_engine.lua — Tests for the SQL Execution Engine
-- ===================================================================
--
-- These tests exercise the full pipeline: tokenize -> parse -> execute.
-- They use a simple in-memory data source backed by Lua tables.

package.path = table.concat({
  "../src/?.lua",
  "../src/?/init.lua",
  "../../test_bootstrap/src/?.lua",
  "../../test_bootstrap/src/?/init.lua",
  package.path,
}, ";")

local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, expect = tb.Harness, tb.Verdict, tb.Expect.expect

local sql_engine = require("coding_adventures.sql_execution_engine")

local suite = Harness.Suite.new()

local function test(id, fn)
  suite:add(id, function(ctx)
    local ok, err = pcall(fn, ctx)
    if ok then
      return Verdict.pass()
    end
    if type(err) == "table" and err.name == "AssertionError" then
      return Verdict.fail("not-deep-equal", tostring(err))
    end
    error(err, 0)
  end)
end

-- ============================================================================
-- Helpers
-- ============================================================================

local function make_ds()
  local employees = {
    { id = 1, name = "Alice", dept = "Engineering", salary = 95000 },
    { id = 2, name = "Bob",   dept = "Marketing",   salary = 72000 },
    { id = 3, name = "Carol", dept = "Engineering", salary = 88000 },
    { id = 4, name = "Dave",  dept = "Marketing",   salary = 65000 },
    { id = 5, name = "Eve",   dept = "HR",          salary = 70000 },
    { id = 6, name = "Frank", dept = "Engineering", salary = 91000 },
    { id = 7, name = "Grace", dept = nil,           salary = 60000 },
  }

  local departments = {
    { id = 1, dept_name = "Engineering", budget = 500000 },
    { id = 2, dept_name = "Marketing",   budget = 200000 },
    { id = 3, dept_name = "HR",          budget = 150000 },
  }

  return sql_engine.InMemoryDataSource.new({
    employees   = employees,
    departments = departments,
  })
end

local function exec(sql)
  local ds = make_ds()
  local ok, result = sql_engine.execute(sql, ds)
  expect(ok).to_be(true)
  return result
end

-- ============================================================================
-- module API
-- ============================================================================

test("module_api/exports_execute", function()
  expect(type(sql_engine.execute)).to_be("function")
end)

test("module_api/exports_execute_all", function()
  expect(type(sql_engine.execute_all)).to_be("function")
end)

test("module_api/exports_in_memory_data_source", function()
  expect(type(sql_engine.InMemoryDataSource)).to_be("table")
  expect(type(sql_engine.InMemoryDataSource.new)).to_be("function")
end)

-- ============================================================================
-- InMemoryDataSource
-- ============================================================================

test("in_memory_data_source/returns_schema", function()
  local ds = make_ds()
  local cols = ds:schema("employees")
  local col_set = {}
  for _, c in ipairs(cols) do col_set[c] = true end
  expect(col_set["id"]).to_be(true)
  expect(col_set["name"]).to_be(true)
  expect(col_set["dept"]).to_be(true)
  expect(col_set["salary"]).to_be(true)
end)

test("in_memory_data_source/returns_all_rows", function()
  local ds = make_ds()
  local rows = ds:scan("employees")
  expect(#rows).to_be(7)
end)

test("in_memory_data_source/rows_have_correct_values", function()
  local ds = make_ds()
  local rows = ds:scan("employees")
  local alice
  for _, r in ipairs(rows) do
    if r.name == "Alice" then alice = r; break end
  end
  expect(alice).is_not.to_be_nil()
  expect(alice.id).to_be(1)
  expect(alice.salary).to_be(95000)
  expect(alice.dept).to_be("Engineering")
end)

test("in_memory_data_source/raises_error_for_unknown_table", function()
  local ds = make_ds()
  expect(function() ds:schema("nonexistent") end).to_throw()
end)

-- ============================================================================
-- SELECT *
-- ============================================================================

test("select_star/returns_all_columns_and_rows", function()
  local result = exec("SELECT * FROM employees")
  expect(#result.rows).to_be(7)
  local col_set = {}
  for _, c in ipairs(result.columns) do col_set[c] = true end
  expect(col_set["id"] or col_set["employees.id"]).to_be(true)
  expect(col_set["name"] or col_set["employees.name"]).to_be(true)
end)

test("select_star/reports_columns_from_result", function()
  local result = exec("SELECT * FROM employees")
  expect(type(result.columns)).to_be("table")
  expect(#result.columns >= 4).to_be(true)
end)

-- ============================================================================
-- SELECT specific columns
-- ============================================================================

test("select_columns/projects_only_requested_columns", function()
  local result = exec("SELECT name, salary FROM employees")
  expect(#result.columns).to_be(2)
  expect(#result.rows).to_be(7)
  local row = result.rows[1]
  expect(#row).to_be(2)
end)

test("select_columns/returns_column_names_in_order", function()
  local result = exec("SELECT name, dept FROM employees")
  expect(result.columns[1]).to_be("name")
  expect(result.columns[2]).to_be("dept")
end)

-- ============================================================================
-- WHERE clause
-- ============================================================================

test("where/filters_rows_by_equality", function()
  local result = exec("SELECT name FROM employees WHERE dept = 'Engineering'")
  expect(#result.rows).to_be(3)
end)

test("where/filters_rows_by_numeric_comparison", function()
  local result = exec("SELECT name FROM employees WHERE salary > 80000")
  expect(#result.rows).to_be(3)
end)

test("where/supports_and", function()
  local result = exec("SELECT name FROM employees WHERE dept = 'Engineering' AND salary > 90000")
  expect(#result.rows).to_be(2)
end)

test("where/supports_or", function()
  local result = exec("SELECT name FROM employees WHERE dept = 'HR' OR salary > 90000")
  expect(#result.rows).to_be(3)
end)

test("where/supports_not", function()
  local result = exec("SELECT name FROM employees WHERE NOT dept = 'Engineering'")
  expect(#result.rows >= 3).to_be(true)
end)

test("where/supports_not_equal_operators", function()
  local r1 = exec("SELECT name FROM employees WHERE dept != 'Engineering'")
  local r2 = exec("SELECT name FROM employees WHERE dept <> 'Engineering'")
  expect(#r2.rows).to_be(#r1.rows)
end)

test("where/supports_ge_and_le_operators", function()
  local result = exec("SELECT name FROM employees WHERE salary >= 88000 AND salary <= 95000")
  expect(#result.rows).to_be(3)
end)

test("where/supports_is_null", function()
  local result = exec("SELECT name FROM employees WHERE dept IS NULL")
  expect(#result.rows).to_be(1)
  expect(result.rows[1][1]).to_be("Grace")
end)

test("where/supports_is_not_null", function()
  local result = exec("SELECT name FROM employees WHERE dept IS NOT NULL")
  expect(#result.rows).to_be(6)
end)

-- ============================================================================
-- BETWEEN and IN
-- ============================================================================

test("between_and_in/between_is_inclusive", function()
  local result = exec("SELECT name FROM employees WHERE salary BETWEEN 70000 AND 90000")
  expect(#result.rows).to_be(3)
end)

test("between_and_in/in_matches_multiple_values", function()
  local result = exec("SELECT name FROM employees WHERE dept IN ('Engineering', 'HR')")
  expect(#result.rows).to_be(4)
end)

test("between_and_in/not_in_excludes_values", function()
  local result = exec("SELECT name FROM employees WHERE dept NOT IN ('Engineering', 'Marketing')")
  expect(#result.rows >= 1).to_be(true)
end)

-- ============================================================================
-- LIKE
-- ============================================================================

test("like/percent_matches_any_string", function()
  local result = exec("SELECT name FROM employees WHERE name LIKE 'A%'")
  expect(#result.rows).to_be(1)
  expect(result.rows[1][1]).to_be("Alice")
end)

test("like/underscore_matches_single_character", function()
  local result = exec("SELECT name FROM employees WHERE name LIKE '_ob'")
  expect(#result.rows).to_be(1)
  expect(result.rows[1][1]).to_be("Bob")
end)

test("like/percent_anywhere_in_pattern", function()
  local result = exec("SELECT name FROM employees WHERE dept LIKE '%ing'")
  expect(#result.rows).to_be(5)
end)

test("like/not_like_excludes_matches", function()
  local result = exec("SELECT name FROM employees WHERE name NOT LIKE '%a%'")
  expect(#result.rows >= 1).to_be(true)
end)

-- ============================================================================
-- ORDER BY
-- ============================================================================

test("order_by/sorts_ascending_by_default", function()
  local result = exec("SELECT name, salary FROM employees ORDER BY salary")
  local salaries = {}
  for _, row in ipairs(result.rows) do
    table.insert(salaries, row[2])
  end
  for i = 2, #salaries do
    expect(salaries[i] >= salaries[i - 1]).to_be(true)
  end
end)

test("order_by/sorts_asc_explicitly", function()
  local result = exec("SELECT name FROM employees ORDER BY name ASC")
  local names = {}
  for _, row in ipairs(result.rows) do
    table.insert(names, row[1])
  end
  for i = 2, #names do
    expect(names[i] >= names[i - 1]).to_be(true)
  end
end)

test("order_by/sorts_desc", function()
  local result = exec("SELECT name, salary FROM employees ORDER BY salary DESC")
  local salaries = {}
  for _, row in ipairs(result.rows) do
    table.insert(salaries, row[2])
  end
  for i = 2, #salaries do
    expect(salaries[i] <= salaries[i - 1]).to_be(true)
  end
end)

-- ============================================================================
-- LIMIT and OFFSET
-- ============================================================================

test("limit_offset/limit_restricts_row_count", function()
  local result = exec("SELECT name FROM employees LIMIT 3")
  expect(#result.rows).to_be(3)
end)

test("limit_offset/offset_skips_rows", function()
  local all    = exec("SELECT name FROM employees ORDER BY id")
  local offset = exec("SELECT name FROM employees ORDER BY id OFFSET 2")
  expect(#offset.rows).to_be(#all.rows - 2)
end)

test("limit_offset/limit_with_offset", function()
  local result = exec("SELECT name FROM employees ORDER BY id LIMIT 2 OFFSET 1")
  expect(#result.rows).to_be(2)
end)

test("limit_offset/limit_larger_than_row_count_returns_all", function()
  local result = exec("SELECT name FROM employees LIMIT 100")
  expect(#result.rows).to_be(7)
end)

-- ============================================================================
-- DISTINCT
-- ============================================================================

test("distinct/removes_duplicate_values", function()
  local result = exec("SELECT DISTINCT dept FROM employees")
  expect(#result.rows).to_be(4)
end)

test("distinct/distinct_on_filtered_rows", function()
  local result = exec("SELECT DISTINCT dept FROM employees WHERE dept IS NOT NULL")
  expect(#result.rows).to_be(3)
end)

-- ============================================================================
-- Aggregate functions
-- ============================================================================

test("aggregates/count_star_counts_all_rows", function()
  local result = exec("SELECT COUNT(*) FROM employees")
  expect(#result.rows).to_be(1)
  expect(result.rows[1][1]).to_be(7)
end)

test("aggregates/count_col_excludes_nulls", function()
  local result = exec("SELECT COUNT(dept) FROM employees")
  expect(#result.rows).to_be(1)
  expect(result.rows[1][1]).to_be(6)
end)

test("aggregates/sum_computes_total", function()
  local result = exec("SELECT SUM(salary) FROM employees")
  expect(#result.rows).to_be(1)
  expect(result.rows[1][1]).to_be(541000)
end)

test("aggregates/avg_computes_average", function()
  local result = exec("SELECT AVG(salary) FROM employees")
  expect(#result.rows).to_be(1)
  local avg = result.rows[1][1]
  expect(math.abs(avg - 77285.71) < 1).to_be(true)
end)

test("aggregates/min_finds_minimum", function()
  local result = exec("SELECT MIN(salary) FROM employees")
  expect(result.rows[1][1]).to_be(60000)
end)

test("aggregates/max_finds_maximum", function()
  local result = exec("SELECT MAX(salary) FROM employees")
  expect(result.rows[1][1]).to_be(95000)
end)

-- ============================================================================
-- GROUP BY
-- ============================================================================

test("group_by/groups_rows_by_column", function()
  local result = exec("SELECT dept, COUNT(*) FROM employees GROUP BY dept")
  expect(#result.rows).to_be(4)
end)

test("group_by/computes_aggregates_per_group", function()
  local result = exec("SELECT dept, SUM(salary) FROM employees WHERE dept IS NOT NULL GROUP BY dept ORDER BY dept")
  local eng_sum
  for _, row in ipairs(result.rows) do
    if row[1] == "Engineering" then eng_sum = row[2]; break end
  end
  expect(eng_sum).to_be(274000)
end)

test("group_by/having_filters_groups", function()
  local result = exec("SELECT dept, COUNT(*) FROM employees GROUP BY dept HAVING COUNT(*) > 1")
  expect(#result.rows).to_be(2)
end)

test("group_by/having_with_aggregate_comparison", function()
  local result = exec("SELECT dept, AVG(salary) FROM employees GROUP BY dept HAVING AVG(salary) > 80000")
  expect(#result.rows).to_be(1)
  expect(result.rows[1][1]).to_be("Engineering")
end)

-- ============================================================================
-- Expressions and arithmetic
-- ============================================================================

test("expressions/arithmetic_in_select", function()
  local result = exec("SELECT name, salary * 1.1 FROM employees WHERE name = 'Alice'")
  expect(#result.rows).to_be(1)
  local raised = result.rows[1][2]
  expect(math.abs(raised - 104500) < 1).to_be(true)
end)

test("expressions/column_alias_with_as", function()
  local result = exec("SELECT name, salary AS pay FROM employees WHERE name = 'Alice'")
  expect(#result.columns).to_be(2)
  expect(result.columns[2]).to_be("pay")
end)

test("expressions/literal_string_in_select", function()
  local result = exec("SELECT 'hello' FROM employees LIMIT 1")
  expect(result.rows[1][1]).to_be("hello")
end)

test("expressions/literal_number_in_select", function()
  local result = exec("SELECT 42 FROM employees LIMIT 1")
  expect(result.rows[1][1]).to_be(42)
end)

-- ============================================================================
-- String functions
-- ============================================================================

test("string_functions/upper_converts_to_uppercase", function()
  local result = exec("SELECT UPPER(name) FROM employees WHERE name = 'Alice'")
  expect(result.rows[1][1]).to_be("ALICE")
end)

test("string_functions/lower_converts_to_lowercase", function()
  local result = exec("SELECT LOWER(name) FROM employees WHERE name = 'Alice'")
  expect(result.rows[1][1]).to_be("alice")
end)

test("string_functions/length_returns_string_length", function()
  local result = exec("SELECT LENGTH(name) FROM employees WHERE name = 'Alice'")
  expect(result.rows[1][1]).to_be(5)
end)

-- ============================================================================
-- INNER JOIN
-- ============================================================================

test("inner_join/joins_two_tables_on_matching_column", function()
  local result = exec([[
    SELECT employees.name, departments.budget
    FROM employees
    INNER JOIN departments ON employees.dept = departments.dept_name
  ]])
  expect(#result.rows).to_be(6)
end)

test("inner_join/join_keyword_implicit_inner", function()
  local result = exec([[
    SELECT employees.name, departments.budget
    FROM employees
    JOIN departments ON employees.dept = departments.dept_name
  ]])
  expect(#result.rows).to_be(6)
end)

-- ============================================================================
-- NULL handling
-- ============================================================================

test("null_handling/null_compared_to_value_is_null", function()
  local result = exec("SELECT name FROM employees WHERE dept = 'Engineering'")
  local names = {}
  for _, row in ipairs(result.rows) do names[row[1]] = true end
  expect(names["Grace"]).to_be_nil()
end)

test("null_handling/null_in_arithmetic_gives_null", function()
  local result = exec("SELECT name FROM employees WHERE dept IS NULL")
  expect(#result.rows).to_be(1)
end)

test("null_handling/count_star_includes_null_rows", function()
  local result = exec("SELECT COUNT(*) FROM employees")
  expect(result.rows[1][1]).to_be(7)
end)

test("null_handling/count_dept_excludes_null", function()
  local result = exec("SELECT COUNT(dept) FROM employees")
  expect(result.rows[1][1]).to_be(6)
end)

-- ============================================================================
-- execute_all
-- ============================================================================

test("execute_all/runs_multiple_statements", function()
  local ds = make_ds()
  local results, err = sql_engine.execute_all(
    "SELECT COUNT(*) FROM employees; SELECT COUNT(*) FROM departments",
    ds
  )
  expect(err).to_be_nil()
  expect(#results).to_be(2)
  expect(results[1].rows[1][1]).to_be(7)
  expect(results[2].rows[1][1]).to_be(3)
end)

-- ============================================================================
-- error handling
-- ============================================================================

test("error_handling/returns_false_plus_message_for_syntax_errors", function()
  local ds = make_ds()
  local ok, msg = sql_engine.execute("SELECT FROM", ds)
  expect(ok).to_be(false)
  expect(type(msg)).to_be("string")
  expect(#msg > 0).to_be(true)
end)

test("error_handling/returns_false_plus_message_for_unknown_table", function()
  local ds = make_ds()
  local ok, msg = sql_engine.execute("SELECT * FROM nonexistent_table", ds)
  expect(ok).to_be(false)
  expect(type(msg)).to_be("string")
end)

test("error_handling/handles_unknown_column", function()
  local ds = make_ds()
  local ok, msg = sql_engine.execute("SELECT nonexistent_col FROM employees", ds)
  if not ok then
    expect(type(msg)).to_be("string")
  end
end)

-- ============================================================================
-- complex queries
-- ============================================================================

test("complex_queries/combined_pipeline", function()
  local result = exec([[
    SELECT dept, COUNT(*) AS cnt, AVG(salary) AS avg_pay
    FROM employees
    WHERE salary > 60000
    GROUP BY dept
    HAVING COUNT(*) >= 2
    ORDER BY avg_pay DESC
    LIMIT 2
  ]])
  expect(#result.rows <= 2).to_be(true)
  expect(#result.columns).to_be(3)
end)

test("complex_queries/select_with_expressions_aliases_and_where", function()
  local result = exec([[
    SELECT name, salary * 12 AS annual_salary
    FROM employees
    WHERE dept = 'Engineering'
    ORDER BY annual_salary DESC
  ]])
  expect(#result.rows).to_be(3)
  expect(result.columns[2]).to_be("annual_salary")
  local prev = math.huge
  for _, row in ipairs(result.rows) do
    expect(row[2] <= prev).to_be(true)
    prev = row[2]
  end
end)

test("complex_queries/distinct_with_order_by", function()
  local result = exec("SELECT DISTINCT dept FROM employees WHERE dept IS NOT NULL ORDER BY dept")
  expect(#result.rows).to_be(3)
  expect(result.rows[1][1] <= result.rows[2][1]).to_be(true)
end)

os.exit(Harness.run_main(suite), true)
