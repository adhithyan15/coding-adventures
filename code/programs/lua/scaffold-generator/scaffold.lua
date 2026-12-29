#!/usr/bin/env lua
-- scaffold.lua — Generate CI-ready Lua package scaffolding
-- ==========================================================
--
-- This tool generates correctly-structured, CI-ready Lua package directories
-- for the coding-adventures monorepo. It creates all required files:
-- rockspec, BUILD, BUILD_windows, source stubs, test stubs, README, CHANGELOG.d.
--
-- === Why This Tool Exists ===
--
-- Hand-crafting packages leads to recurring CI failures: missing BUILD files,
-- wrong test patterns, missing dependency installs. This tool eliminates
-- those failures by generating packages that compile, lint, and pass tests
-- out of the box. Then you fill in the business logic.
--
-- === Usage ===
--
--   lua scaffold.lua PACKAGE_NAME [options]
--
--     --depends-on dep1,dep2    Comma-separated list of sibling packages
--     --layer N                 Layer number for README context
--     --description "text"      One-line package description
--     --type library|program    Package type (default: library)
--     --dry-run                 Print what would be generated
--     --help                    Show help

local VALID_NAME_PATTERN = "^[a-z][a-z0-9]*%-?[a-z0-9%-]*$"
local VALID_LANGUAGES = { lua = true, perl = true }

-- =========================================================================
-- Name normalization
-- =========================================================================

--- Convert kebab-case to snake_case: "logic-gates" → "logic_gates"
local function to_snake_case(kebab)
    return (kebab:gsub("%-", "_"))
end

--- Convert kebab-case to PascalCase: "logic-gates" → "LogicGates"
local function to_pascal_case(kebab)
    return (kebab:gsub("(%a)([%w]*)", function(first, rest)
        return first:upper() .. rest
    end):gsub("%-", ""))
end

-- =========================================================================
-- File I/O helpers
-- =========================================================================

--- Create a directory and all parent directories.
local function mkdir_p(path)
    -- Normalize to forward slashes for the command.
    local normalized = path:gsub("\\", "/")
    local sep = package.config:sub(1, 1)
    if sep == "\\" then
        -- Windows: use mkdir with backslashes
        os.execute('mkdir "' .. path:gsub("/", "\\") .. '" 2>nul')
    else
        os.execute('mkdir -p "' .. normalized .. '"')
    end
end

--- Write content to a file, creating parent directories as needed.
local function write_file(path, content)
    local dir = path:match("(.+)[/\\][^/\\]+$")
    if dir then
        mkdir_p(dir)
    end
    local f = io.open(path, "w")
    if not f then
        error("Could not write to: " .. path)
    end
    f:write(content)
    f:close()
end

--- Check if a directory exists.
local function dir_exists(path)
    local lfs_ok, lfs = pcall(require, "lfs")
    if lfs_ok then
        local attr = lfs.attributes(path)
        return attr ~= nil and attr.mode == "directory"
    end
    local sep = package.config:sub(1, 1)
    if sep == "\\" then
        local ok = os.execute('if exist "' .. path:gsub("/", "\\") .. '" (exit 0) else (exit 1)')
        return ok == true or ok == 0
    else
        local ok = os.execute('test -d "' .. path .. '"')
        return ok == true or ok == 0
    end
end

--- Check if a file exists.
local function file_exists(path)
    local f = io.open(path, "r")
    if f then f:close() return true end
    return false
end

-- =========================================================================
-- Dependency resolution
-- =========================================================================

--- Read direct dependencies of a Lua package from its rockspec file.
--
-- Scans the dependencies = { ... } block for entries matching
-- "coding-adventures-*", strips version specifiers, and converts
-- rockspec names back to kebab-case package names.
--
-- @param pkg_dir string Path to the package directory.
-- @return table List of kebab-case dependency names.
local function read_lua_deps(pkg_dir)
    -- Find rockspec file.
    local rockspec_path = nil
    local lfs_ok, lfs = pcall(require, "lfs")
    if lfs_ok then
        local ok, iter, state = pcall(lfs.dir, pkg_dir)
        if ok then
            for name in iter, state do
                if name:match("%.rockspec$") then
                    rockspec_path = pkg_dir .. "/" .. name
                    break
                end
            end
        end
    else
        local sep = package.config:sub(1, 1)
        local cmd
        if sep == "\\" then
            cmd = 'dir /b "' .. pkg_dir:gsub("/", "\\") .. '\\*.rockspec" 2>nul'
        else
            cmd = 'ls "' .. pkg_dir .. '"/*.rockspec 2>/dev/null'
        end
        local handle = io.popen(cmd)
        if handle then
            local result = handle:read("*l")
            handle:close()
            if result and result ~= "" then
                local name = result:match("([^/\\]+)$") or result
                rockspec_path = pkg_dir .. "/" .. name:match("^%s*(.-)%s*$")
            end
        end
    end

    if not rockspec_path then return {} end

    local f = io.open(rockspec_path, "r")
    if not f then return {} end
    local text = f:read("*a")
    f:close()

    local deps = {}
    local in_deps = false
    for line in text:gmatch("[^\n]+") do
        local stripped = line:match("^%s*(.-)%s*$")
        if not in_deps then
            if stripped:match("dependencies") and stripped:match("=") and stripped:match("{") then
                in_deps = true
                if stripped:match("}") then
                    for dep_str in stripped:gmatch('"(coding%-adventures%-[^"]+)"') do
                        local name = dep_str:match("^coding%-adventures%-(.+)$")
                        if name then
                            name = name:match("^([%w%-]+)") -- strip version
                            deps[#deps + 1] = name
                        end
                    end
                    break
                end
            end
        else
            if stripped:match("}") then break end
            for dep_str in stripped:gmatch('"(coding%-adventures%-[^"]+)"') do
                local name = dep_str:match("^coding%-adventures%-(.+)$")
                if name then
                    name = name:match("^([%w%-]+)") -- strip version
                    deps[#deps + 1] = name
                end
            end
        end
    end
    return deps
end

--- Read direct dependencies of a Perl package from its cpanfile.
--
-- Scans for lines matching:
--   requires 'coding-adventures-<name>';
--
-- @param pkg_dir string Path to the package directory.
-- @return table List of kebab-case dependency names.
local function read_perl_deps(pkg_dir)
    local cpanfile_path = pkg_dir .. "/cpanfile"
    local f = io.open(cpanfile_path, "r")
    if not f then return {} end
    local text = f:read("*a")
    f:close()

    local deps = {}
    for line in text:gmatch("[^\n]+") do
        -- Skip comment lines
        if not line:match("^%s*#") then
            local name = line:match("requires%s+['\"]coding%-adventures%-([^'\"]+)['\"]")
            if name then
                deps[#deps + 1] = name
            end
        end
    end
    return deps
end

--- Compute all transitive dependencies via BFS.
--
-- @param direct_deps table List of direct dependency names (kebab-case).
-- @param base_dir string Path to code/packages/lua/.
-- @return table Sorted list of all transitive dependency names.
local function transitive_closure(direct_deps, base_dir)
    local visited = {}
    local visited_set = {}
    local queue = {}

    for _, dep in ipairs(direct_deps) do
        if not visited_set[dep] then
            queue[#queue + 1] = dep
        end
    end

    while #queue > 0 do
        local dep = table.remove(queue, 1)
        if not visited_set[dep] then
            visited_set[dep] = true
            visited[#visited + 1] = dep
            local dep_dir = base_dir .. "/" .. to_snake_case(dep)
            local sub_deps = read_lua_deps(dep_dir)
            for _, dd in ipairs(sub_deps) do
                if not visited_set[dd] then
                    queue[#queue + 1] = dd
                end
            end
        end
    end

    table.sort(visited)
    return visited
end

--- Topological sort via Kahn's algorithm. Returns leaf-first order.
--
-- @param all_deps table List of all dependency names.
-- @param base_dir string Path to code/packages/lua/.
-- @return table Dependencies in install order (leaves first).
local function topological_sort(all_deps, base_dir)
    local dep_set = {}
    for _, dep in ipairs(all_deps) do
        dep_set[dep] = true
    end

    -- Build adjacency: graph[dep] = list of deps it depends on (within our set)
    local graph = {}
    local in_degree = {}
    for _, dep in ipairs(all_deps) do
        graph[dep] = {}
        in_degree[dep] = 0
    end

    for _, dep in ipairs(all_deps) do
        local dep_dir = base_dir .. "/" .. to_snake_case(dep)
        local sub_deps = read_lua_deps(dep_dir)
        for _, dd in ipairs(sub_deps) do
            if dep_set[dd] then
                graph[dep][#graph[dep] + 1] = dd
                in_degree[dep] = in_degree[dep] + 1
            end
        end
    end

    -- Start with leaves (in_degree == 0)
    local queue = {}
    for _, dep in ipairs(all_deps) do
        if in_degree[dep] == 0 then
            queue[#queue + 1] = dep
        end
    end
    table.sort(queue)

    local result = {}
    while #queue > 0 do
        local node = table.remove(queue, 1)
        result[#result + 1] = node
        -- Decrease in-degree for nodes that depend on this one.
        for _, dep in ipairs(all_deps) do
            for _, dd in ipairs(graph[dep]) do
                if dd == node then
                    in_degree[dep] = in_degree[dep] - 1
                    if in_degree[dep] == 0 then
                        queue[#queue + 1] = dep
                        table.sort(queue)
                    end
                    break
                end
            end
        end
    end

    if #result ~= #all_deps then
        error(string.format("circular dependency detected: resolved %d of %d", #result, #all_deps))
    end

    return result
end

--- Read dependencies for a given language.
--
-- @param pkg_dir string Path to the package directory.
-- @param lang string "lua" or "perl".
-- @return table List of kebab-case dependency names.
local function read_deps(pkg_dir, lang)
    if lang == "perl" then
        return read_perl_deps(pkg_dir)
    else
        return read_lua_deps(pkg_dir)
    end
end

-- =========================================================================
-- File generation
-- =========================================================================

-- =========================================================================
-- Perl file generation
-- =========================================================================

--- Convert kebab-case to CamelCase for Perl module names.
-- "logic-gates" → "LogicGates"
local function to_camel_case(kebab)
    local result = kebab:gsub("(%a)([%w]*)", function(first, rest)
        return first:upper() .. rest
    end):gsub("%-", "")
    return result
end

--- Generate Perl package files.
--
-- @param target_dir string Target directory path.
-- @param pkg_name string Kebab-case package name.
-- @param description string Package description.
-- @param layer_ctx string Layer context string.
-- @param direct_deps table Direct dependency names.
-- @param ordered_deps table Transitive deps in install order.
local function generate_perl_files(target_dir, pkg_name, description, layer_ctx, direct_deps, ordered_deps)
    local camel = to_camel_case(pkg_name)

    -- PREREQ_PM entries
    local prereq_pm_str = ""
    if #direct_deps > 0 then
        local entries = {}
        for _, dep in ipairs(direct_deps) do
            entries[#entries + 1] = string.format("        'CodingAdventures::%s' => 0,", to_camel_case(dep))
        end
        prereq_pm_str = "    PREREQ_PM        => {\n" .. table.concat(entries, "\n") .. "\n    },\n"
    end

    local makefile_pl = string.format([[use strict;
use warnings;
use ExtUtils::MakeMaker;

WriteMakefile(
    NAME             => 'CodingAdventures::%s',
    VERSION_FROM     => 'lib/CodingAdventures/%s.pm',
    ABSTRACT         => '%s',
    AUTHOR           => 'coding-adventures',
    LICENSE          => 'mit',
    MIN_PERL_VERSION => '5.026000',
%s    TEST_REQUIRES    => {
        'Test2::V0' => 0,
    },
    META_MERGE       => {
        'meta-spec' => { version => 2 },
        resources   => {
            repository => {
                type => 'git',
                url  => 'https://github.com/adhithyan15/coding-adventures.git',
                web  => 'https://github.com/adhithyan15/coding-adventures',
            },
        },
    },
);
]], camel, camel, description, prereq_pm_str)

    local cpanfile_dep_lines = ""
    for _, dep in ipairs(direct_deps) do
        cpanfile_dep_lines = cpanfile_dep_lines .. string.format("requires 'coding-adventures-%s';\n", dep)
    end
    local cpanfile = string.format([[# Runtime dependencies
%s
# Test dependencies
on 'test' => sub {
    requires 'Test2::V0';
};
]], cpanfile_dep_lines)

    local dep_uses = ""
    for _, dep in ipairs(direct_deps) do
        dep_uses = dep_uses .. string.format("use CodingAdventures::%s;\n", to_camel_case(dep))
    end
    if dep_uses ~= "" then dep_uses = dep_uses .. "\n" end

    local module_pm = string.format([[package CodingAdventures::%s;

# ============================================================================
# CodingAdventures::%s — %s
# ============================================================================
#
# This module is part of the coding-adventures project, an educational
# computing stack built from logic gates up through interpreters and
# compilers.
#
# %s
#
# Usage:
#
#   use CodingAdventures::%s;
#
# ============================================================================

use strict;
use warnings;

our $VERSION = '0.01';

%s# TODO: Implement %s

1;

__END__

=head1 NAME

CodingAdventures::%s - %s

=head1 SYNOPSIS

    use CodingAdventures::%s;

=head1 DESCRIPTION

%s

=head1 VERSION

Version 0.01

=head1 AUTHOR

coding-adventures

=head1 LICENSE

MIT

=cut
]], camel, camel, description, layer_ctx, camel, dep_uses, camel, camel, description, camel, description)

    local load_t = string.format([[use strict;
use warnings;
use Test2::V0;

use_ok('CodingAdventures::%s');

# Verify the module exports a version number.
ok(CodingAdventures::%s->VERSION, 'has a VERSION');

done_testing;
]], camel, camel)

    local basic_t = string.format([[use strict;
use warnings;
use Test2::V0;

use CodingAdventures::%s;

# TODO: Replace this placeholder with real tests.
ok(1, '%s module loaded successfully');

done_testing;
]], camel, camel)

    local build_lines = {}
    for _, dep in ipairs(ordered_deps) do
        build_lines[#build_lines + 1] = string.format("cd ../%s && cpanm --with-test --installdeps --quiet .", dep)
    end
    build_lines[#build_lines + 1] = "cpanm --with-test --installdeps --quiet ."
    build_lines[#build_lines + 1] = "prove -l -v t/"
    local build = table.concat(build_lines, "\n") .. "\n"

    -- BUILD_windows: a real recipe, never an echo skip or a fall-through to the Unix
    -- BUILD (BUILD-002 W2/W6; mirrors the Go scaffold generator).  It runs the shared
    -- helper, which picks Strawberry Perl, installs Test2::V0 if needed, puts each
    -- sibling's lib\ on @INC with absolute -I paths and runs prove.  The `REM prereqs:`
    -- line is load-bearing: the build-tool validator requires Perl BUILD files to name
    -- every transitive sibling, and `-Deps` alone does not look like a ../name reference.
    local build_windows_lines = {}
    if #ordered_deps == 0 then
        build_windows_lines[#build_windows_lines + 1] = "REM prereqs: (none)"
    else
        local refs = {}
        for _, dep in ipairs(ordered_deps) do
            refs[#refs + 1] = "../" .. dep
        end
        build_windows_lines[#build_windows_lines + 1] = "REM prereqs: " .. table.concat(refs, " ")
    end
    local helper = "powershell -NoProfile -ExecutionPolicy Bypass -File ..\\..\\..\\scripts\\run-perl-tests-windows.ps1"
    if #ordered_deps > 0 then
        helper = helper .. " -Deps " .. table.concat(ordered_deps, ",")
    end
    build_windows_lines[#build_windows_lines + 1] = helper
    local build_windows = table.concat(build_windows_lines, "\n") .. "\n"

    write_file(target_dir .. "/Makefile.PL", makefile_pl)
    write_file(target_dir .. "/cpanfile", cpanfile)
    write_file(target_dir .. "/lib/CodingAdventures/" .. camel .. ".pm", module_pm)
    write_file(target_dir .. "/t/00-load.t", load_t)
    write_file(target_dir .. "/t/01-basic.t", basic_t)
    write_file(target_dir .. "/BUILD", build)
    write_file(target_dir .. "/BUILD_windows", build_windows)
end

--- Generate the rockspec file content.
local function generate_rockspec(pkg_name, description, direct_deps)
    local snake = to_snake_case(pkg_name)

    local deps_lines = '    "lua >= 5.4",\n'
    for _, dep in ipairs(direct_deps) do
        deps_lines = deps_lines .. string.format('    "coding-adventures-%s >= 0.1.0",\n', dep)
    end

    return string.format([[package = "coding-adventures-%s"
version = "0.1.0-1"
source = {
    url = "git://github.com/adhithyan15/coding-adventures.git",
}
description = {
    summary = "%s",
    license = "MIT",
}
dependencies = {
%s}
build = {
    type = "builtin",
    modules = {
        ["coding_adventures.%s"] = "src/coding_adventures/%s/init.lua",
    },
}
]], pkg_name, description, deps_lines, snake, snake)
end

--- Generate the init.lua content.
local function generate_init_lua(pkg_name, description, layer_ctx)
    local snake = to_snake_case(pkg_name)
    return string.format([[-- %s — %s
--
-- This package is part of the coding-adventures monorepo, a ground-up
-- implementation of the computing stack from transistors to operating systems.
-- %s

local %s = {}

%s.VERSION = "0.1.0"

return %s
]], pkg_name, description, layer_ctx, snake, snake, snake)
end

--- Generate the test file content.
local function generate_test_lua(pkg_name)
    local snake = to_snake_case(pkg_name)

    -- Build a require path. Tests run from the tests/ directory, so we need
    -- to add the parent's src/ to the path.
    return string.format([[-- Tests for %s.

-- Add src/ to the module search path so we can require the package.
package.path = "../src/?.lua;" .. "../src/?/init.lua;" .. package.path

local %s = require("coding_adventures.%s")

describe("%s", function()
    it("has a version", function()
        assert.are.equal("0.1.0", %s.VERSION)
    end)
end)
]], pkg_name, snake, snake, pkg_name, snake)
end

--- Generate the BUILD file content.
--
-- Dependencies are resolved at test time via package.path in the test files
-- (adding sibling package src/ directories). No luarocks install needed —
-- the packages aren't published to LuaRocks, they're local siblings.
local function generate_build(direct_deps, ordered_deps, pkg_name)
    return "cd tests && busted . --verbose --pattern=test_\n"
end

--- Generate the README.md content.
local function generate_readme(pkg_name, description, layer, direct_deps)
    local lines = {
        "# " .. pkg_name,
        "",
        description,
        "",
    }

    if layer > 0 then
        lines[#lines + 1] = "## Layer " .. layer
        lines[#lines + 1] = ""
        lines[#lines + 1] = "This package is part of Layer " .. layer .. " of the coding-adventures computing stack."
        lines[#lines + 1] = ""
    end

    if #direct_deps > 0 then
        lines[#lines + 1] = "## Dependencies"
        lines[#lines + 1] = ""
        for _, dep in ipairs(direct_deps) do
            lines[#lines + 1] = "- " .. dep
        end
        lines[#lines + 1] = ""
    end

    lines[#lines + 1] = "## Development"
    lines[#lines + 1] = ""
    lines[#lines + 1] = "```bash"
    lines[#lines + 1] = "# Run tests"
    lines[#lines + 1] = "bash BUILD"
    lines[#lines + 1] = "```"
    lines[#lines + 1] = ""

    return table.concat(lines, "\n")
end

--- Generate CHANGELOG.d/: the preamble and the first entry.
-- The changelog is sharded from the first commit: the preamble in _meta.md
-- and one file per entry (CI-S20). The heading carries no date, so the
-- shard name (rank, slug, SHA-256 of the heading) is a constant.
local CHANGELOG_SHARD = "00010-0-1-0-3ba7e5b6.md"
local CHANGELOG_META = [[# Changelog

All notable changes to this package will be documented in this file.

]]

local function generate_changelog()
    local today = os.date("%Y-%m-%d")
    return string.format([[## [0.1.0]

Released %s.

### Added

- Initial package scaffolding generated by scaffold-generator
]], today)
end

-- =========================================================================
-- Main scaffold logic
-- =========================================================================

--- Find the monorepo root by walking up from cwd looking for .git/.
local function find_repo_root()
    -- Try to get current directory.
    local handle = io.popen("pwd 2>/dev/null || cd 2>nul")
    if not handle then return nil end
    local cwd = handle:read("*l")
    handle:close()
    if not cwd then return nil end
    cwd = cwd:match("^%s*(.-)%s*$")

    -- Walk up looking for .git.
    local d = cwd
    while true do
        if dir_exists(d .. "/.git") then
            return d
        end
        local parent = d:match("^(.+)[/\\][^/\\]+$")
        if not parent or parent == d then
            return nil
        end
        d = parent
    end
end

--- Scaffold a package (Lua or Perl).
local function scaffold_one(opts)
    local pkg_name = opts.pkg_name
    local description = opts.description
    local layer = opts.layer
    local direct_deps = opts.direct_deps
    local dry_run = opts.dry_run
    local repo_root = opts.repo_root
    local pkg_type = opts.pkg_type
    local lang = opts.lang or "lua"

    local base_category = pkg_type == "library" and "packages" or "programs"
    local base_dir = repo_root .. "/code/" .. base_category .. "/" .. lang

    -- Perl uses kebab-case dirs; Lua uses snake_case.
    local dir_fn = (lang == "perl") and function(n) return n end or to_snake_case
    local target_dir = base_dir .. "/" .. dir_fn(pkg_name)

    -- Check if directory already exists.
    if dir_exists(target_dir) then
        error("directory already exists: " .. target_dir)
    end

    -- Check that all direct dependencies exist.
    for _, dep in ipairs(direct_deps) do
        local dep_dir = base_dir .. "/" .. dir_fn(dep)
        if not dir_exists(dep_dir) then
            error("dependency '" .. dep .. "' not found at " .. dep_dir)
        end
    end

    -- Compute transitive deps and install order using the appropriate reader.
    local all_deps, ordered_deps
    if lang == "perl" then
        -- For Perl, build transitive closure using read_perl_deps.
        local visited = {}
        local visited_set = {}
        local queue = {}
        for _, dep in ipairs(direct_deps) do
            if not visited_set[dep] then queue[#queue + 1] = dep end
        end
        while #queue > 0 do
            local dep = table.remove(queue, 1)
            if not visited_set[dep] then
                visited_set[dep] = true
                visited[#visited + 1] = dep
                local dep_dir = base_dir .. "/" .. dep
                local sub_deps = read_perl_deps(dep_dir)
                for _, dd in ipairs(sub_deps) do
                    if not visited_set[dd] then queue[#queue + 1] = dd end
                end
            end
        end
        table.sort(visited)
        all_deps = visited

        -- Topological sort for Perl deps.
        local dep_set = {}
        for _, d in ipairs(all_deps) do dep_set[d] = true end
        local graph = {}
        local in_degree = {}
        for _, d in ipairs(all_deps) do
            graph[d] = {}
            in_degree[d] = 0
        end
        for _, d in ipairs(all_deps) do
            local sub = read_perl_deps(base_dir .. "/" .. d)
            for _, dd in ipairs(sub) do
                if dep_set[dd] then
                    graph[d][#graph[d] + 1] = dd
                    in_degree[d] = in_degree[d] + 1
                end
            end
        end
        local sort_queue = {}
        for _, d in ipairs(all_deps) do
            if in_degree[d] == 0 then sort_queue[#sort_queue + 1] = d end
        end
        table.sort(sort_queue)
        ordered_deps = {}
        while #sort_queue > 0 do
            local node = table.remove(sort_queue, 1)
            ordered_deps[#ordered_deps + 1] = node
            for _, d in ipairs(all_deps) do
                for _, dd in ipairs(graph[d]) do
                    if dd == node then
                        in_degree[d] = in_degree[d] - 1
                        if in_degree[d] == 0 then
                            sort_queue[#sort_queue + 1] = d
                            table.sort(sort_queue)
                        end
                        break
                    end
                end
            end
        end
    else
        all_deps = transitive_closure(direct_deps, base_dir)
        ordered_deps = topological_sort(all_deps, base_dir)
    end

    local layer_ctx = layer > 0 and ("Layer " .. layer .. " in the computing stack.") or ""

    if dry_run then
        print(string.format("[dry-run] Would create %s package at: %s", lang, target_dir))
        print("  Direct deps: " .. table.concat(direct_deps, ", "))
        print("  All transitive deps: " .. table.concat(all_deps, ", "))
        print("  Install order: " .. table.concat(ordered_deps, ", "))
        return
    end

    if lang == "perl" then
        generate_perl_files(target_dir, pkg_name, description, layer_ctx, direct_deps, ordered_deps)
    else
        local snake = to_snake_case(pkg_name)
        -- Generate all Lua files.
        write_file(
            target_dir .. "/coding-adventures-" .. pkg_name .. "-0.1.0-1.rockspec",
            generate_rockspec(pkg_name, description, direct_deps)
        )
        write_file(
            target_dir .. "/src/coding_adventures/" .. snake .. "/init.lua",
            generate_init_lua(pkg_name, description, layer_ctx)
        )
        write_file(
            target_dir .. "/tests/test_" .. snake .. ".lua",
            generate_test_lua(pkg_name)
        )
        write_file(target_dir .. "/BUILD", generate_build(direct_deps, ordered_deps, pkg_name))
        -- A real recipe, never an echo skip (BUILD-002 W6): the same busted run as BUILD.
        write_file(target_dir .. "/BUILD_windows", generate_build(direct_deps, ordered_deps, pkg_name))
    end
    write_file(target_dir .. "/README.md", generate_readme(pkg_name, description, layer, direct_deps))
    write_file(target_dir .. "/CHANGELOG.d/_meta.md", CHANGELOG_META)
    write_file(target_dir .. "/CHANGELOG.d/" .. CHANGELOG_SHARD, generate_changelog())

    print(string.format("Created %s package at: %s", lang, target_dir))
end

-- =========================================================================
-- Argument parsing
-- =========================================================================

local function parse_args()
    local opts = {
        pkg_name = nil,
        pkg_type = "library",
        lang = "lua",
        direct_deps = {},
        layer = 0,
        description = "",
        dry_run = false,
    }

    if #arg == 0 or arg[1] == "--help" or arg[1] == "-h" then
        print("Usage: lua scaffold.lua PACKAGE_NAME [options]")
        print()
        print("Generate a CI-ready package for the coding-adventures monorepo.")
        print()
        print("Arguments:")
        print("  PACKAGE_NAME             Kebab-case package name (e.g., logic-gates)")
        print()
        print("Options:")
        print("  --depends-on dep1,dep2   Comma-separated sibling package names")
        print("  --layer N                Layer number for README context")
        print("  --description \"text\"     One-line package description")
        print("  --type library|program   Package type (default: library)")
        print("  --language lua|perl      Target language (default: lua)")
        print("  --dry-run                Print what would be generated")
        print("  --help                   Show this help")
        os.exit(0)
    end

    opts.pkg_name = arg[1]

    local i = 2
    while i <= #arg do
        if arg[i] == "--depends-on" or arg[i] == "-d" then
            i = i + 1
            if arg[i] then
                for raw_dep in arg[i]:gmatch("([^,]+)") do
                    local dep = raw_dep:match("^%s*(.-)%s*$")
                    if dep ~= "" then
                        opts.direct_deps[#opts.direct_deps + 1] = dep
                    end
                end
            end
        elseif arg[i] == "--layer" then
            i = i + 1
            opts.layer = tonumber(arg[i]) or 0
        elseif arg[i] == "--description" then
            i = i + 1
            opts.description = arg[i] or ""
        elseif arg[i] == "--type" or arg[i] == "-t" then
            i = i + 1
            opts.pkg_type = arg[i] or "library"
        elseif arg[i] == "--language" or arg[i] == "-l" then
            i = i + 1
            opts.lang = arg[i] or "lua"
        elseif arg[i] == "--dry-run" then
            opts.dry_run = true
        end
        i = i + 1
    end

    -- Validate package name.
    if not opts.pkg_name:match(VALID_NAME_PATTERN) then
        io.stderr:write("scaffold-generator: invalid package name '" .. opts.pkg_name .. "' (must be kebab-case)\n")
        os.exit(1)
    end

    -- Validate language.
    if not VALID_LANGUAGES[opts.lang] then
        io.stderr:write("scaffold-generator: unknown language '" .. opts.lang .. "' (valid: lua, perl)\n")
        os.exit(1)
    end

    return opts
end

-- =========================================================================
-- Main
-- =========================================================================

local function main()
    local opts = parse_args()

    local repo_root = find_repo_root()
    if not repo_root then
        io.stderr:write("scaffold-generator: not inside a git repository\n")
        os.exit(1)
    end

    opts.repo_root = repo_root

    local ok, err = pcall(scaffold_one, opts)
    if not ok then
        io.stderr:write("scaffold-generator: " .. tostring(err) .. "\n")
        os.exit(1)
    end
end

main()
