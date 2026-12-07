defmodule BuildTool.GitDiffTest do
  use ExUnit.Case, async: true

  alias BuildTool.GitDiff
  alias BuildTool.GlobMatch.PatternError

  setup do
    repo_root = Path.join(System.tmp_dir!(), "build_tool_gitdiff_test")
    package_root = Path.join([repo_root, "code", "packages", "python", "demo"])

    package = %{
      name: "python/demo",
      path: package_root,
      language: "python",
      is_starlark: true,
      declared_srcs: ["src/*.py", "[z-a].py"]
    }

    {:ok, repo_root: repo_root, package: package}
  end

  test "validates every declared source before an earlier pattern can match", context do
    assert_raise PatternError, "ambiguous or descending character class in glob pattern", fn ->
      GitDiff.map_files_to_packages(
        ["code/packages/python/demo/src/main.py"],
        [context.package],
        context.repo_root
      )
    end
  end

  test "validates every declared source before the BUILD fast path", context do
    assert_raise PatternError, "ambiguous or descending character class in glob pattern", fn ->
      GitDiff.map_files_to_packages(
        ["code/packages/python/demo/BUILD"],
        [context.package],
        context.repo_root
      )
    end
  end

  test "validates every declared source before inspecting changed files", context do
    assert_raise PatternError, "ambiguous or descending character class in glob pattern", fn ->
      GitDiff.map_files_to_packages([], [context.package], context.repo_root)
    end
  end

  # Raw paths from git (issue #20999).
  #
  # The repository is described as a `git fast-import` stream. The odd paths are
  # C-quoted inside the stream, so they live only in git's object database and
  # never have to exist on disk (NTFS cannot hold a newline or a double quote).
  #
  #   commit 1:  mover-src/src/moved.py
  #   commit 2:  + umlaut/src/<u-umlaut>.py
  #              + newline/src/line<LF>break.py
  #              + quoted/src/q"u\o.py
  #              mover-src/src/moved.py  ->  mover-dst/src/moved.py
  @odd_paths_stream ~S"""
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

  """

  @odd_packages ["umlaut", "newline", "quoted", "mover-src", "mover-dst"]

  defp make_odd_paths_repo do
    root =
      Path.join(System.tmp_dir!(), "build_tool_odd_paths_#{System.unique_integer([:positive])}")

    File.rm_rf!(root)
    File.mkdir_p!(root)
    on_exit(fn -> File.rm_rf(root) end)

    for args <- [
          ["init", "-q"],
          ["symbolic-ref", "HEAD", "refs/heads/main"],
          # Let git store names Windows could not check out.
          ["config", "core.protectNTFS", "false"],
          # Git's default, pinned so a developer's own config cannot hide the bug.
          ["config", "core.quotePath", "true"]
        ] do
      {_, 0} = System.cmd("git", args, cd: root)
    end

    # System.cmd cannot feed stdin, so the stream goes through a file that the
    # shell redirects. A CRLF checkout of this test must not leak into it.
    File.write!(
      Path.join(root, "odd-paths.stream"),
      String.replace(@odd_paths_stream, "\r\n", "\n")
    )

    {_, 0} = System.shell("git fast-import --quiet < odd-paths.stream", cd: root)
    # Files named like the revisions must not make git refuse to answer.
    for decoy <- ["HEAD~1", "HEAD~1...HEAD", "HEAD~1..HEAD"] do
      File.write!(Path.join(root, decoy), "")
    end

    root
  end

  test "unusual path bytes still select their packages" do
    root = make_odd_paths_repo()

    changed = GitDiff.get_changed_files(root, "HEAD~1")

    assert Enum.sort(changed) == [
             "code/packages/python/mover-dst/src/moved.py",
             "code/packages/python/mover-src/src/moved.py",
             "code/packages/python/newline/src/line\nbreak.py",
             "code/packages/python/quoted/src/q\"u\\o.py",
             "code/packages/python/umlaut/src/\u00FC.py"
           ]

    packages =
      Enum.map(@odd_packages, fn name ->
        %{name: name, path: Path.join(root, "code/packages/python/#{name}")}
      end)

    assert GitDiff.map_files_to_packages(changed, packages, root) == MapSet.new(@odd_packages)
  end

  test "an unknown base yields no files" do
    root = make_odd_paths_repo()

    assert GitDiff.get_changed_files(root, "no-such-ref") == []
  end

  test "truncated output is a failed diff and invalid UTF-8 is replaced" do
    assert GitDiff.parse_nul_paths("a/x.ex\0b/y") == []
    assert GitDiff.parse_nul_paths("") == []
    assert GitDiff.parse_nul_paths(<<"a/", 0xFF, ".ex", 0>>) == ["a/\uFFFD.ex"]
  end
end
