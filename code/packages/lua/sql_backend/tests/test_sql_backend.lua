package.path = table.concat({
  "../src/?.lua",
  "../src/?/init.lua",
  "../../test_bootstrap/src/?.lua",
  "../../test_bootstrap/src/?/init.lua",
  package.path,
}, ";")

local tb = require("coding_adventures.test_bootstrap")
local Harness, Verdict, expect = tb.Harness, tb.Verdict, tb.Expect.expect

local backend = require("coding_adventures.sql_backend")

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

local function new_users_backend()
  local db = backend.InMemoryBackend.new()
  db:create_table("users", {
    backend.column_def({ name = "id", type_name = "INTEGER", primary_key = true }),
    backend.column_def({ name = "name", type_name = "TEXT", not_null = true }),
    backend.column_def({ name = "email", type_name = "TEXT", unique = true }),
  }, { if_not_exists = false })
  return db
end

local function expect_error(kind, fn)
  local ok, err = pcall(fn)
  expect(ok).to_be(false)
  expect(err.kind).to_be(kind)
  return err
end

test("values/classifies_and_compares_sql_values", function()
  expect(backend.is_sql_value(nil)).to_be(true)
  expect(backend.is_sql_value(false)).to_be(true)
  expect(backend.is_sql_value(42)).to_be(true)
  expect(backend.is_sql_value(1.5)).to_be(true)
  expect(backend.is_sql_value("text")).to_be(true)
  expect(backend.is_sql_value(backend.blob("abc"))).to_be(true)
  expect(backend.is_sql_value({})).to_be(false)

  expect(backend.sql_type_name(nil)).to_be("NULL")
  expect(backend.sql_type_name(true)).to_be("BOOLEAN")
  expect(backend.sql_type_name("x")).to_be("TEXT")
  expect(backend.sql_type_name(backend.blob("x"))).to_be("BLOB")

  expect(backend.compare(nil, 1) < 0).to_be(true)
  expect(backend.compare(false, true) < 0).to_be(true)
  expect(backend.compare(1, 2) < 0).to_be(true)
  expect(backend.compare("b", "a") > 0).to_be(true)
  expect(backend.compare(backend.blob("a"), backend.blob("a"))).to_be(0)
end)

test("iterators_and_cursors/return_copies_rather_than_stored_rows", function()
  local rows = { { id = 1, name = "Ada" }, { id = 2, name = "Grace" } }
  local iter = backend.ListRowIterator.new(rows)
  local first = iter:next()
  first.name = "mutated"
  expect(iter:next().name).to_be("Grace")
  expect(iter:next()).to_be_nil()

  local cursor = backend.ListCursor.new(rows, "users")
  expect(cursor:next().name).to_be("Ada")
  local current = cursor:current_row()
  current.name = "mutated"
  expect(cursor:current_row().name).to_be("Ada")
  expect(cursor:current_index()).to_be(1)
end)

test("backend/creates_tables_inserts_rows_and_exposes_schema_provider", function()
  local db = new_users_backend()
  db:insert("users", { id = 1, name = "Ada" })
  db:insert("users", { id = 2, name = "Grace", email = "grace@example.test" })

  expect(db:tables()[1]).to_be("users")
  expect(db:columns("USERS")[1].name).to_be("id")
  expect(backend.backend_as_schema_provider(db):columns("users")[2]).to_be("name")

  local rows = db:scan("users"):to_table()
  expect(#rows).to_be(2)
  expect(rows[1].name).to_be("Ada")
  expect(rows[1].email).to_be_nil()
  expect(rows[2].email).to_be("grace@example.test")
end)

test("backend/raises_typed_errors_for_duplicate_and_unknown_tables", function()
  local db = new_users_backend()
  expect_error("TableAlreadyExists", function()
    db:create_table("users", {}, { if_not_exists = false })
  end)
  db:create_table("users", {}, { if_not_exists = true })
  expect_error("TableNotFound", function() db:columns("missing") end)
end)

test("constraints/enforces_primary_key_not_null_unique_and_unknown_column", function()
  local db = new_users_backend()
  db:insert("users", { id = 1, name = "Ada" })

  expect_error("ConstraintViolation", function() db:insert("users", { id = 2 }) end)
  expect_error("ConstraintViolation", function() db:insert("users", { id = 1, name = "Ada Again" }) end)
  expect_error("ColumnNotFound", function() db:insert("users", { id = 3, name = "Lin", missing = 1 }) end)
end)

test("constraints/allows_multiple_null_unique_values_and_rejects_duplicates", function()
  local db = new_users_backend()
  db:insert("users", { id = 1, name = "Ada" })
  db:insert("users", { id = 2, name = "Grace" })
  db:insert("users", { id = 3, name = "Lin", email = "lin@example.test" })

  expect_error("ConstraintViolation", function()
    db:insert("users", { id = 4, name = "Other Lin", email = "lin@example.test" })
  end)
end)

test("positioned_writes/updates_and_deletes_current_cursor_row", function()
  local db = new_users_backend()
  db:insert("users", { id = 1, name = "Ada" })
  db:insert("users", { id = 2, name = "Grace" })

  local cursor = db:open_cursor("users")
  cursor:next()
  db:update("users", cursor, { name = "Augusta Ada" })
  expect(db:scan("users"):to_table()[1].name).to_be("Augusta Ada")

  cursor:next()
  db:delete("users", cursor)
  local rows = db:scan("users"):to_table()
  expect(#rows).to_be(1)
  expect(rows[1].name).to_be("Augusta Ada")
end)

test("ddl/adds_columns_with_defaults_and_drops_tables", function()
  local db = new_users_backend()
  db:insert("users", { id = 1, name = "Ada" })
  db:add_column("users", backend.column_def({ name = "active", type_name = "BOOLEAN", default = true }))

  expect(db:scan("users"):to_table()[1].active).to_be(true)
  expect_error("ColumnAlreadyExists", function()
    db:add_column("users", backend.column_def({ name = "ACTIVE", type_name = "BOOLEAN" }))
  end)

  db:drop_table("users", { if_exists = false })
  expect_error("TableNotFound", function() db:scan("users") end)
  db:drop_table("users", { if_exists = true })
end)

test("indexes/scans_ranges_and_fetches_rows_by_rowid", function()
  local db = new_users_backend()
  db:insert("users", { id = 1, name = "Ada" })
  db:insert("users", { id = 2, name = "Grace" })
  db:insert("users", { id = 3, name = "Lin" })
  db:create_index(backend.index_def({ name = "idx_users_name", table = "users", columns = { "name" } }))

  local rowids = db:scan_index("idx_users_name", { "G" }, { "M" }, { lo_inclusive = false, hi_inclusive = false })
  local rows = db:scan_by_rowids("users", rowids):to_table()
  expect(#rows).to_be(2)
  expect(rows[1].name).to_be("Grace")
  expect(rows[2].name).to_be("Lin")

  expect(db:list_indexes("users")[1].name).to_be("idx_users_name")
  expect_error("IndexAlreadyExists", function()
    db:create_index(backend.index_def({ name = "idx_users_name", table = "users", columns = { "id" } }))
  end)
  db:drop_index("idx_users_name")
  expect(#db:list_indexes()).to_be(0)
  db:drop_index("idx_users_name", { if_exists = true })
  expect_error("IndexNotFound", function() db:scan_index("idx_users_name") end)
end)

test("indexes/enforces_unique_indexes_on_insert_and_update", function()
  local db = new_users_backend()
  db:create_index(backend.index_def({ name = "idx_email", table = "users", columns = { "email" }, unique = true }))
  db:insert("users", { id = 1, name = "Ada", email = "ada@example.test" })
  db:insert("users", { id = 2, name = "Grace", email = "grace@example.test" })

  expect_error("ConstraintViolation", function()
    db:insert("users", { id = 3, name = "Other Ada", email = "ada@example.test" })
  end)
  local cursor = db:open_cursor("users")
  cursor:next()
  cursor:next()
  expect_error("ConstraintViolation", function()
    db:update("users", cursor, { email = "ada@example.test" })
  end)
end)

test("transactions/rolls_back_and_commits_snapshots", function()
  local db = new_users_backend()
  local tx = db:begin_transaction()
  db:insert("users", { id = 1, name = "Ada" })
  db:rollback(tx)
  expect(#db:scan("users"):to_table()).to_be(0)

  tx = db:begin_transaction()
  db:insert("users", { id = 2, name = "Grace" })
  db:commit(tx)
  expect(#db:scan("users"):to_table()).to_be(1)
end)

test("transactions/rolls_back_to_savepoint_while_keeping_it_alive", function()
  local db = new_users_backend()
  local tx = db:begin_transaction()
  db:insert("users", { id = 1, name = "Ada" })
  db:create_savepoint("after_ada")
  db:insert("users", { id = 2, name = "Grace" })
  db:rollback_to_savepoint("after_ada")
  expect(#db:scan("users"):to_table()).to_be(1)
  db:release_savepoint("after_ada")
  db:commit(tx)
end)

test("triggers_and_versions/stores_trigger_definitions_and_version_fields", function()
  local db = new_users_backend()
  local initial_schema_version = db.schema_version
  local trigger = backend.trigger_def({
    name = "users_ai",
    table = "users",
    timing = "after",
    event = "insert",
    body = "SELECT 1",
  })
  db:create_trigger(trigger)

  expect(db.schema_version > initial_schema_version).to_be(true)
  expect(db:list_triggers("users")[1].name).to_be("users_ai")
  expect_error("TriggerAlreadyExists", function() db:create_trigger(trigger) end)

  db.user_version = 7
  expect(db.user_version).to_be(7)
  db:drop_trigger("users_ai")
  expect(#db:list_triggers("users")).to_be(0)
  db:drop_trigger("users_ai", { if_exists = true })
  expect_error("TriggerNotFound", function() db:drop_trigger("users_ai") end)
end)

os.exit(Harness.run_main(suite), true)
