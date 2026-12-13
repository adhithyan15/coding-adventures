# frozen_string_literal: true

# test_git_diff.rb -- Tests for git-based change detection
# ========================================================
#
# These tests verify the map_files_to_packages function, which is the
# core logic of git diff-based change detection. We test shell BUILD
# packages, Starlark strict filtering, mixed packages, and edge cases.
#
# get_changed_files shells out to git, so its tests build a throwaway
# repository and check that unusual path bytes survive the trip.

require_relative "test_helper"

class TestGitDiff < Minitest::Test
  include TestHelper

  # -- Helper to create a simple package struct --------------------------------
  #
  # The Package Data.define doesn't have is_starlark/declared_srcs fields,
  # so we create a test double that responds to those methods.

  # SimplePackage is a test stand-in for packages with Starlark metadata.
  # We use Struct here because Package = Data.define doesn't include
  # is_starlark and declared_srcs fields.
  SimplePackage = Struct.new(:name, :path, :build_commands, :language,
                             :is_starlark, :declared_srcs, keyword_init: true) do
    def initialize(name:, path:, build_commands: [], language: "python",
                   is_starlark: false, declared_srcs: [])
      super
    end
  end

  # -- Shell BUILD packages (legacy behavior) ----------------------------------

  def test_shell_build_any_file_triggers
    # Shell BUILD packages: any file under the package triggers rebuild.
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python"
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/foo/src/main.py"],
      packages, Pathname("/repo")
    )

    assert changed["python/foo"]
  end

  def test_shell_build_readme_triggers
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python"
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/foo/README.md"],
      packages, Pathname("/repo")
    )

    assert changed["python/foo"]
  end

  def test_shell_build_changelog_triggers
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python"
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/foo/CHANGELOG.md"],
      packages, Pathname("/repo")
    )

    assert changed["python/foo"]
  end

  def test_shell_build_other_package_no_trigger
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python"
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/bar/src/main.py"],
      packages, Pathname("/repo")
    )

    refute changed["python/foo"]
  end

  # -- Starlark strict filtering -----------------------------------------------

  def test_starlark_source_file_matches
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python",
        is_starlark: true,
        declared_srcs: ["src/**/*.py", "tests/**/*.py", "pyproject.toml"]
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/foo/src/main.py"],
      packages, Pathname("/repo")
    )

    assert changed["python/foo"]
  end

  def test_starlark_nested_source_matches
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python",
        is_starlark: true,
        declared_srcs: ["src/**/*.py"]
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/foo/src/a/b.py"],
      packages, Pathname("/repo")
    )

    assert changed["python/foo"]
  end

  def test_starlark_test_file_matches
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python",
        is_starlark: true,
        declared_srcs: ["src/**/*.py", "tests/**/*.py"]
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/foo/tests/test_main.py"],
      packages, Pathname("/repo")
    )

    assert changed["python/foo"]
  end

  def test_starlark_literal_pattern_matches
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python",
        is_starlark: true,
        declared_srcs: ["pyproject.toml"]
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/foo/pyproject.toml"],
      packages, Pathname("/repo")
    )

    assert changed["python/foo"]
  end

  def test_starlark_invalid_later_glob_fails_before_matching
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python",
        is_starlark: true,
        declared_srcs: ["*.py", "[z-a].py"]
      )
    ]

    error = assert_raises(BuildTool::GlobMatch::InvalidPatternError) do
      BuildTool::GitDiff.map_files_to_packages(
        ["code/packages/python/foo/a.py"],
        packages, Pathname("/repo")
      )
    end

    assert_equal BuildTool::GlobMatch::INVALID_PATTERN_MESSAGE, error.message
  end

  def test_starlark_invalid_glob_fails_before_changed_file_enumeration
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python",
        is_starlark: true,
        declared_srcs: ["[z-a].py"]
      )
    ]

    assert_raises(BuildTool::GlobMatch::InvalidPatternError) do
      BuildTool::GitDiff.map_files_to_packages([], packages, Pathname("/repo"))
    end
  end

  def test_starlark_readme_does_not_trigger
    # This is the key behavior: README.md edits should NOT trigger
    # rebuilds for Starlark packages with declared srcs.
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python",
        is_starlark: true,
        declared_srcs: ["src/**/*.py", "tests/**/*.py", "pyproject.toml"]
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/foo/README.md"],
      packages, Pathname("/repo")
    )

    refute changed["python/foo"]
  end

  def test_starlark_changelog_does_not_trigger
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python",
        is_starlark: true,
        declared_srcs: ["src/**/*.py"]
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/foo/CHANGELOG.md"],
      packages, Pathname("/repo")
    )

    refute changed["python/foo"]
  end

  def test_starlark_docs_does_not_trigger
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python",
        is_starlark: true,
        declared_srcs: ["src/**/*.py"]
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/foo/docs/guide.md"],
      packages, Pathname("/repo")
    )

    refute changed["python/foo"]
  end

  def test_starlark_build_file_always_triggers
    # BUILD file changes always trigger, even in strict mode.
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python",
        is_starlark: true,
        declared_srcs: ["src/**/*.py"]
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/foo/BUILD"],
      packages, Pathname("/repo")
    )

    assert changed["python/foo"]
  end

  def test_starlark_build_linux_always_triggers
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python",
        is_starlark: true,
        declared_srcs: ["src/**/*.py"]
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/foo/BUILD_linux"],
      packages, Pathname("/repo")
    )

    assert changed["python/foo"]
  end

  # -- Starlark without declared srcs (fallback) --------------------------------

  def test_starlark_no_declared_srcs_any_file_triggers
    # Starlark package but with empty DeclaredSrcs: falls back to any-file.
    packages = [
      SimplePackage.new(
        name: "go/bar",
        path: Pathname("/repo/code/packages/go/bar"),
        language: "go",
        is_starlark: true,
        declared_srcs: []
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/go/bar/README.md"],
      packages, Pathname("/repo")
    )

    assert changed["go/bar"]
  end

  # -- Mixed packages ----------------------------------------------------------

  def test_mixed_strict_and_loose
    packages = [
      SimplePackage.new(
        name: "python/strict",
        path: Pathname("/repo/code/packages/python/strict"),
        language: "python",
        is_starlark: true,
        declared_srcs: ["src/**/*.py"]
      ),
      SimplePackage.new(
        name: "python/loose",
        path: Pathname("/repo/code/packages/python/loose"),
        language: "python"
      )
    ]

    # README in strict package: no trigger.
    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/strict/README.md"],
      packages, Pathname("/repo")
    )
    refute changed["python/strict"]

    # README in loose package: triggers.
    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/loose/README.md"],
      packages, Pathname("/repo")
    )
    assert changed["python/loose"]
  end

  # -- Multiple files ----------------------------------------------------------

  def test_multiple_files_multiple_packages
    packages = [
      SimplePackage.new(
        name: "python/a",
        path: Pathname("/repo/code/packages/python/a"),
        language: "python",
        is_starlark: true,
        declared_srcs: ["src/**/*.py"]
      ),
      SimplePackage.new(
        name: "ruby/b",
        path: Pathname("/repo/code/packages/ruby/b"),
        language: "ruby"
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      [
        "code/packages/python/a/src/foo.py",
        "code/packages/ruby/b/lib/bar.rb",
        "code/packages/python/a/README.md"  # should NOT trigger
      ],
      packages, Pathname("/repo")
    )

    assert changed["python/a"], "python/a should be changed (src/foo.py matches)"
    assert changed["ruby/b"], "ruby/b should be changed (shell BUILD, any file)"
  end

  # -- Edge cases --------------------------------------------------------------

  def test_no_changed_files
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python"
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages([], packages, Pathname("/repo"))
    assert_empty changed
  end

  def test_file_outside_any_package
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python"
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["README.md", ".github/workflows/ci.yml"],
      packages, Pathname("/repo")
    )

    assert_empty changed
  end

  def test_prefix_collision_avoided
    # "foobar" should NOT match package "foo".
    packages = [
      SimplePackage.new(
        name: "python/foo",
        path: Pathname("/repo/code/packages/python/foo"),
        language: "python"
      )
    ]

    changed = BuildTool::GitDiff.map_files_to_packages(
      ["code/packages/python/foobar/src/main.py"],
      packages, Pathname("/repo")
    )

    refute changed["python/foo"]
  end

  # -- Raw paths from git (issue #20999) ---------------------------------------
  #
  # A repository described as a `git fast-import` stream. The odd paths are
  # C-quoted inside the stream, so they live only in git's object database and
  # never have to exist on disk (NTFS cannot hold a newline or a double quote).
  #
  #   commit 1:  mover-src/src/moved.py
  #   commit 2:  + umlaut/src/<u-umlaut>.py
  #              + newline/src/line<LF>break.py
  #              + quoted/src/q"u\o.py
  #              mover-src/src/moved.py  ->  mover-dst/src/moved.py
  ODD_PATHS_STREAM = <<~'STREAM'
    commit refs/heads/main
    committer t <t@example.invalid> 0 +0000
    data 4
    base
    M 100644 inline code/packages/python/mover-src/src/moved.py
    data 2
    x

    commit refs/heads/main
    committer t <t@example.invalid> 1 +0000
    data 6
    change
    M 100644 inline "code/packages/python/umlaut/src/\303\274.py"
    data 2
    x

    M 100644 inline "code/packages/python/newline/src/line\nbreak.py"
    data 2
    x

    M 100644 inline "code/packages/python/quoted/src/q\"u\\o.py"
    data 2
    x

    D code/packages/python/mover-src/src/moved.py
    M 100644 inline code/packages/python/mover-dst/src/moved.py
    data 2
    x

  STREAM

  ODD_PACKAGES = %w[umlaut newline quoted mover-src mover-dst].freeze

  def test_truncated_output_counts_as_a_failed_diff
    assert_nil BuildTool::GitDiff.parse_nul_paths("a/x.rb\0b/y")
    assert_empty BuildTool::GitDiff.parse_nul_paths("")
  end

  def test_odd_paths_still_select_their_packages
    with_odd_paths_repo do |root|
      changed = BuildTool::GitDiff.get_changed_files(root, "HEAD~1")

      assert_equal [
        "code/packages/python/mover-dst/src/moved.py",
        "code/packages/python/mover-src/src/moved.py",
        "code/packages/python/newline/src/line\nbreak.py",
        "code/packages/python/quoted/src/q\"u\\o.py",
        "code/packages/python/umlaut/src/ü.py"
      ], changed.sort

      packages = ODD_PACKAGES.map do |name|
        SimplePackage.new(name: name, path: Pathname(root) / "code/packages/python" / name)
      end
      selected = BuildTool::GitDiff.map_files_to_packages(changed, packages, root)

      assert_equal ODD_PACKAGES.sort, selected.keys.sort
    end
  end

  def test_unknown_base_returns_nil
    with_odd_paths_repo do |root|
      assert_nil BuildTool::GitDiff.get_changed_files(root, "no-such-ref")
    end
  end

  private

  def with_odd_paths_repo
    Dir.mktmpdir("build_tool_git") do |root|
      [
        %w[init -q],
        %w[symbolic-ref HEAD refs/heads/main],
        # Let git store names Windows could not check out.
        %w[config core.protectNTFS false],
        # Git's default, pinned so a developer's own config cannot hide the bug.
        %w[config core.quotePath true]
      ].each { |args| assert system("git", *args, chdir: root), "git #{args.first} failed" }

      IO.popen(["git", "fast-import", "--quiet"], "wb", chdir: root) do |io|
        io.write(ODD_PATHS_STREAM)
      end
      assert Process.last_status.success?, "git fast-import failed"
      # Files named like the revisions must not make git refuse to answer.
      ["HEAD~1", "HEAD~1...HEAD", "HEAD~1..HEAD"].each do |decoy|
        File.write(File.join(root, decoy), "")
      end

      yield root
    end
  end
end
