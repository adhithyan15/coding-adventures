from __future__ import annotations

from pathlib import Path

from build_tool.ci_workflow import analyze_ci_workflow_patch
from build_tool.cli import _compute_languages_needed
from build_tool.discovery import Package


def test_analyze_ci_workflow_patch_allows_toolchain_scoped_dotnet_changes():
    change = analyze_ci_workflow_patch(
        """
@@ -312,0 +313,6 @@
+      - name: Set up .NET
+        if: needs.detect.outputs.needs_dotnet == 'true'
+        uses: actions/setup-dotnet@v4
+        with:
+          dotnet-version: '9.0.x'
"""
    )

    assert not change.requires_full_rebuild
    assert change.toolchains == frozenset({"dotnet"})


def test_analyze_ci_workflow_patch_allows_shared_jvm_toolchain_changes():
    change = analyze_ci_workflow_patch(
        """
@@ -314,0 +315,17 @@
+      - name: Set up JDK 21
+        if: needs.detect.outputs.needs_java == 'true' || needs.detect.outputs.needs_kotlin == 'true'
+        uses: actions/setup-java@v4
+        with:
+          distribution: 'temurin'
+          java-version: '21'
+      - name: Set up Gradle
+        if: needs.detect.outputs.needs_java == 'true' || needs.detect.outputs.needs_kotlin == 'true'
+        uses: gradle/actions/setup-gradle@v6.3.0
+      - name: Disable long-lived Gradle services on Windows CI
+        if: (needs.detect.outputs.needs_java == 'true' || needs.detect.outputs.needs_kotlin == 'true') && runner.os == 'Windows'
+        shell: bash
+        run: |
+          {
+            echo 'GRADLE_OPTS=-Dorg.gradle.daemon=false -Dorg.gradle.vfs.watch=false'
+          } >> "$GITHUB_ENV"
"""
    )

    assert not change.requires_full_rebuild
    assert change.toolchains == frozenset({"java", "kotlin"})


def test_analyze_ci_workflow_patch_allows_dart_toolchain_changes():
    change = analyze_ci_workflow_patch(
        """
@@ -345,0 +346,6 @@
+      - name: Set up Dart
+        if: needs.detect.outputs.needs_dart == 'true'
+        uses: dart-lang/setup-dart@v1
+      - name: Verify Dart
+        run: dart --version
"""
    )

    assert not change.requires_full_rebuild
    assert change.toolchains == frozenset({"dart"})


def test_analyze_ci_workflow_patch_allows_verified_lua_cache_and_fallback():
    change = analyze_ci_workflow_patch(
        """
@@ -409,0 +410,14 @@
+      - name: Restore pinned Lua 5.4.7 cache
+        id: lua-cache
+        uses: actions/cache@v4
+        with:
-          luaVersion: "5.4"
+          path: .lua
+          key: lua-5.4.7-${{ runner.os }}-${{ runner.arch }}
+      - name: Install pinned Lua 5.4.7 from verified mirrors
+        shell: bash
+        run: |
+          if [ "$RUNNER_OS" = "macOS" ]; then
+            brew install readline ncurses
+          else
+            sudo apt-get install -q libreadline-dev libncurses-dev
+          fi
+          python3 code/scripts/setup_lua.py --prefix .lua
"""
    )

    assert not change.requires_full_rebuild
    assert change.toolchains == frozenset({"lua"})


def test_analyze_ci_workflow_patch_ignores_comment_only_changes():
    change = analyze_ci_workflow_patch(
        """
@@ -316,2 +316,2 @@
-          # .NET 8 is the current LTS release.
+          # .NET 9 is the current LTS release.
"""
    )

    assert not change.requires_full_rebuild
    assert change.toolchains == frozenset()


def test_analyze_ci_workflow_patch_requires_full_rebuild_for_build_command_changes():
    change = analyze_ci_workflow_patch(
        """
@@ -404,1 +404,1 @@
-          $BT -root . -validate-build-files -language all
+          $BT -root . -force -validate-build-files -language all
"""
    )

    assert change.requires_full_rebuild


def test_compute_languages_needed_includes_safe_ci_workflow_toolchains():
    packages = [
        Package(
            name="python/logic-gates",
            path=Path("/repo/code/packages/python/logic-gates"),
            build_commands=[],
            language="python",
        )
    ]

    needed = _compute_languages_needed(
        packages,
        {"python/logic-gates"},
        False,
        frozenset({"dotnet"}),
    )

    assert needed["go"] is True
    assert needed["python"] is True
    assert needed["dotnet"] is True
    assert needed["rust"] is False


def test_compute_languages_needed_includes_safe_jvm_ci_workflow_toolchains():
    packages = [
        Package(
            name="python/logic-gates",
            path=Path("/repo/code/packages/python/logic-gates"),
            build_commands=[],
            language="python",
        )
    ]

    needed = _compute_languages_needed(
        packages,
        {"python/logic-gates"},
        False,
        frozenset({"java", "kotlin"}),
    )

    assert needed["go"] is True
    assert needed["python"] is True
    assert needed["java"] is True
    assert needed["kotlin"] is True
    assert needed["dotnet"] is False


def test_compute_languages_needed_collapses_csharp_and_fsharp_to_dotnet():
    packages = [
        Package(
            name=f"{language}/demo",
            path=Path(f"/repo/code/packages/{language}/demo"),
            build_commands=[],
            language=language,
        )
        for language in ("csharp", "fsharp")
    ]

    needed = _compute_languages_needed(
        packages,
        {"csharp/demo", "fsharp/demo"},
        False,
        frozenset(),
    )

    assert needed["dotnet"] is True
    assert "csharp" not in needed
    assert "fsharp" not in needed


def test_compute_languages_needed_includes_affected_dart_toolchain():
    package = Package(
        name="dart/demo",
        path=Path("/repo/code/packages/dart/demo"),
        build_commands=[],
        language="dart",
    )

    needed = _compute_languages_needed(
        [package], {package.name}, False, frozenset()
    )

    assert needed["dart"] is True


# The file header git writes before the first hunk of a ci.yml patch.
FILE_HEADER = (
    "diff --git a/ci.yml b/ci.yml\nindex 1..2 100644\n--- a/ci.yml\n+++ b/ci.yml\n"
)

# Characters that some reader (YAML, str.splitlines) takes as a line break
# but git does not.
OTHER_LINE_BREAKS = (
    "\r",
    "\x0b",
    "\x0c",
    "\x1c",
    "\x1d",
    "\x1e",
    "\x85",
    "\u2028",
    "\u2029",
)


def test_hunk_lines_that_look_like_file_headers_are_classified():
    # Inside a hunk, a removed "-- runs-on: x" reads "--- runs-on: x" and an
    # added "++ runs-on: y" reads "+++ runs-on: y". Only the file header's
    # own lines (from "diff --git" to the first "@@") are skipped (#21853).
    header = FILE_HEADER
    change = analyze_ci_workflow_patch(
        header + "@@ -1 +1 @@\n--- runs-on: x\n+++ runs-on: y\n"
    )
    assert change.requires_full_rebuild

    scoped = analyze_ci_workflow_patch(
        header
        + "@@ -1 +1 @@\n"
        + "-      - uses: actions/setup-dotnet@v4\n"
        + "+      - uses: actions/setup-dotnet@v5\n"
    )
    assert not scoped.requires_full_rebuild
    assert scoped.toolchains == frozenset({"dotnet"})


def test_only_newline_ends_a_patch_line():
    # git ends lines at "\n" only. A ci.yml comment may hold any of the
    # characters below; str.splitlines() would split there, and a fragment
    # "diff --git x" would then read as a file header and hide every later
    # line of the hunk. Here those lines add a self-hosted job with write
    # permissions, which must force a full rebuild.
    header = FILE_HEADER
    for separator in OTHER_LINE_BREAKS:
        patch = (
            header
            + "@@ -10,0 +11,4 @@\n"
            + f"+  # note{separator}diff --git x\n"
            + "+  evil:\n"
            + "+    runs-on: self-hosted\n"
            + "+    permissions: write-all\n"
        )
        assert analyze_ci_workflow_patch(patch).requires_full_rebuild, repr(separator)


def test_a_line_break_git_does_not_see_makes_the_patch_unreadable():
    # "+  # note<break>  runs-on: x" is one comment line to git, but YAML
    # breaks at "\r" (and YAML 1.1 at "\x85", U+2028, U+2029), so Actions
    # may see a shared runs-on edit. No fragment here looks like a header:
    # this is the line-break rule on its own.
    from build_tool.ci_workflow import UNREADABLE_CI_WORKFLOW_CHANGE

    for separator in OTHER_LINE_BREAKS:
        patch = f"@@ -1,0 +2 @@\n+  # note{separator}  runs-on: self-hosted\n"
        change = analyze_ci_workflow_patch(patch)
        assert change == UNREADABLE_CI_WORKFLOW_CHANGE, repr(separator)


def test_a_second_file_header_after_a_hunk_is_unreadable():
    # The patch is for ci.yml alone, so a header after a hunk is not git's.
    from build_tool.ci_workflow import UNREADABLE_CI_WORKFLOW_CHANGE

    header = "diff --git a/ci.yml b/ci.yml\n--- a/ci.yml\n+++ b/ci.yml\n"
    patch = header + "@@ -1 +1 @@\n-a\n+b\n" + header + "@@ -1 +1 @@\n+  runs-on: x\n"
    assert analyze_ci_workflow_patch(patch) == UNREADABLE_CI_WORKFLOW_CHANGE


def test_a_crlf_patch_reads_like_an_lf_one():
    lf = (
        "@@ -1 +1 @@\n"
        "-      - uses: actions/setup-dotnet@v4\n"
        "+      - uses: actions/setup-dotnet@v5\n"
    )
    crlf = lf.replace("\n", "\r\n")
    assert analyze_ci_workflow_patch(crlf) == analyze_ci_workflow_patch(lf)
    assert analyze_ci_workflow_patch(crlf).toolchains == frozenset({"dotnet"})
