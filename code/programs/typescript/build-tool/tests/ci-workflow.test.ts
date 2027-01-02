import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import {
  analyzeCIWorkflowPatch,
  sortedToolchains,
} from "../src/ci-workflow.js";

describe("analyzeCIWorkflowPatch", () => {
  it("allows toolchain-scoped dotnet changes", () => {
    const change = analyzeCIWorkflowPatch(`
@@ -312,0 +313,6 @@
+      - name: Set up .NET
+        if: needs.detect.outputs.needs_dotnet == 'true'
+        uses: actions/setup-dotnet@v4
+        with:
+          dotnet-version: '9.0.x'
`);

    expect(change.requiresFullRebuild).toBe(false);
    expect(sortedToolchains(change.toolchains)).toEqual(["dotnet"]);
  });

  it("allows shared jvm toolchain changes", () => {
    const change = analyzeCIWorkflowPatch(`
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
`);

    expect(change.requiresFullRebuild).toBe(false);
    expect(sortedToolchains(change.toolchains)).toEqual(["java", "kotlin"]);
  });

  it("allows a verified Lua cache and source fallback", () => {
    const change = analyzeCIWorkflowPatch(`
@@ -409,0 +410,14 @@
+      - name: Restore pinned Lua 5.4.7 cache
+        id: lua-cache
+        uses: actions/cache@v4
+        with:
-          luaVersion: "5.4"
+          path: .lua
+          key: lua-5.4.7-\${{ runner.os }}-\${{ runner.arch }}
+      - name: Install pinned Lua 5.4.7 from verified mirrors
+        shell: bash
+        run: |
+          if [ "$RUNNER_OS" = "macOS" ]; then
+            brew install readline ncurses
+          else
+            sudo apt-get install -q libreadline-dev libncurses-dev
+          fi
+          python3 code/scripts/setup_lua.py --prefix .lua
`);

    expect(change.requiresFullRebuild).toBe(false);
    expect(sortedToolchains(change.toolchains)).toEqual(["lua"]);
  });

  it("ignores comment-only changes", () => {
    const change = analyzeCIWorkflowPatch(`
@@ -316,2 +316,2 @@
-          # .NET 8 is the current LTS release.
+          # .NET 9 is the current LTS release.
`);

    expect(change.requiresFullRebuild).toBe(false);
    expect(sortedToolchains(change.toolchains)).toEqual([]);
  });

  it("requires a full rebuild for build command changes", () => {
    const change = analyzeCIWorkflowPatch(`
@@ -404,1 +404,1 @@
-          $BT -root . -validate-build-files -language all
+          $BT -root . -force -validate-build-files -language all
`);

    expect(change.requiresFullRebuild).toBe(true);
  });

  it("requires a full rebuild for unknown workflow changes", () => {
    const change = analyzeCIWorkflowPatch(`
@@ -170,0 +171,1 @@
+      timeout-minutes: 45
`);

    expect(change.requiresFullRebuild).toBe(true);
  });
});
