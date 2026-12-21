#!/usr/bin/env perl

use strict;
use warnings;
use FindBin qw($Bin);
use lib "$Bin/../lib";

use Test2::V0;

use CodingAdventures::BuildTool::CIWorkflow;

subtest 'allows toolchain-scoped dotnet changes' => sub {
    my $change = CodingAdventures::BuildTool::CIWorkflow::analyze_patch(<<'PATCH');
@@ -312,0 +313,6 @@
+      - name: Set up .NET
+        if: needs.detect.outputs.needs_dotnet == 'true'
+        uses: actions/setup-dotnet@v4
+        with:
+          dotnet-version: '9.0.x'
PATCH

    ok(!$change->{requires_full_rebuild}, 'dotnet-only workflow change stays scoped');
    is(
        [ CodingAdventures::BuildTool::CIWorkflow::sorted_toolchains($change->{toolchains}) ],
        ['dotnet'],
        'detects the dotnet toolchain',
    );
};

subtest 'a changed line that looks like a file header is still classified' => sub {
    # A removed "-- runs-on: x" reads "--- runs-on: x" inside a hunk. Only
    # the file header's own "---" and "+++" lines are skipped.
    my $patch = "diff --git a/ci.yml b/ci.yml\nindex 1..2 100644\n--- a/ci.yml\n+++ b/ci.yml\n"
        . "\@\@ -1 +1 \@\@\n--- runs-on: x\n+++ runs-on: y\n";
    ok(CodingAdventures::BuildTool::CIWorkflow::analyze_patch($patch)->{requires_full_rebuild},
        'the shared edit forces a full rebuild');
    my $header_only = "diff --git a/ci.yml b/ci.yml\nindex 1..2 100644\n--- a/ci.yml\n+++ b/ci.yml\n"
        . "\@\@ -1 +1 \@\@\n-      - uses: actions/setup-dotnet\@v4\n+      - uses: actions/setup-dotnet\@v5\n";
    is([ CodingAdventures::BuildTool::CIWorkflow::sorted_toolchains(
        CodingAdventures::BuildTool::CIWorkflow::analyze_patch($header_only)->{toolchains}) ],
        ['dotnet'], 'the real header lines are skipped');
};

subtest 'allows shared jvm toolchain changes' => sub {
    my $change = CodingAdventures::BuildTool::CIWorkflow::analyze_patch(<<'PATCH');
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
PATCH

    ok(!$change->{requires_full_rebuild}, 'jvm workflow change stays scoped');
    is(
        [ CodingAdventures::BuildTool::CIWorkflow::sorted_toolchains($change->{toolchains}) ],
        ['java', 'kotlin'],
        'detects the java and kotlin toolchains',
    );
};

subtest 'ignores comment-only changes' => sub {
    my $change = CodingAdventures::BuildTool::CIWorkflow::analyze_patch(<<'PATCH');
@@ -316,2 +316,2 @@
-          # .NET 8 is the current LTS release.
+          # .NET 9 is the current LTS release.
PATCH

    ok(!$change->{requires_full_rebuild}, 'comment-only change stays scoped');
    is(
        [ CodingAdventures::BuildTool::CIWorkflow::sorted_toolchains($change->{toolchains}) ],
        [],
        'comment-only change does not claim toolchains',
    );
};

subtest 'requires a full rebuild for build command changes' => sub {
    my $change = CodingAdventures::BuildTool::CIWorkflow::analyze_patch(<<'PATCH');
@@ -404,1 +404,1 @@
-          $BT -root . -validate-build-files -language all
+          $BT -root . -force -validate-build-files -language all
PATCH

    ok($change->{requires_full_rebuild}, 'shared build command changes remain unsafe');
};

subtest 'requires a full rebuild for unknown workflow changes' => sub {
    my $change = CodingAdventures::BuildTool::CIWorkflow::analyze_patch(<<'PATCH');
@@ -170,0 +171,1 @@
+      timeout-minutes: 45
PATCH

    ok($change->{requires_full_rebuild}, 'unknown workflow edits stay conservative');
};

done_testing();
