import BuildToolCore
import Foundation
import Testing

// Change detection against a real repository (issue #20999).
//
// The repository is described as a `git fast-import` stream. Odd paths are
// C-quoted inside the stream, so they live only in git's object database and
// never have to exist on disk.
//
//   commit 1:  mover-src/src/moved.py
//   commit 2:  + umlaut/src/<u-umlaut>.py
//              + <extra, per test>
//              mover-src/src/moved.py  ->  mover-dst/src/moved.py
private func repositoryStream(extra: String = "") -> String {
    #"""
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

    D code/packages/python/mover-src/src/moved.py
    M 100644 inline code/packages/python/mover-dst/src/moved.py
    data 2
    x


    """# + extra
}

private func makeRepository(_ stream: String) throws -> String {
    let root = try makeTempDirectory(label: "build_tool_swift_gitdiff")
    try runGitCommand(["init", "-q"], in: root)
    try runGitCommand(["symbolic-ref", "HEAD", "refs/heads/main"], in: root)
    // Let git store names Windows could not check out.
    try runGitCommand(["config", "core.protectNTFS", "false"], in: root)
    // Git's default, pinned so a developer's own config cannot hide the bug.
    try runGitCommand(["config", "core.quotePath", "true"], in: root)

    // fast-import reads standard input, so the stream goes through a file
    // that an alias redirects. A CRLF checkout of this source must not leak
    // into it.
    try writeFile(
        root + "/stream.txt",
        stream.replacingOccurrences(of: "\r\n", with: "\n")
    )
    try runGitCommand(
        ["-c", "alias.load=!git fast-import --quiet < stream.txt", "load"],
        in: root
    )
    // Files named like the revisions must not make git refuse to answer.
    for decoy in ["HEAD~1", "HEAD~1...HEAD", "HEAD~1..HEAD"] {
        try writeFile(root + "/" + decoy, "")
    }
    return root
}

@Test
func changeDetectionSelectsNonAsciiAndBothSidesOfARename() throws {
    let root = try makeRepository(repositoryStream())
    defer { try? FileManager.default.removeItem(atPath: root) }

    let changed = GitDiff.getChangedFiles(repoRoot: root, diffBase: "HEAD~1")

    #expect(
        changed.sorted() == [
            "code/packages/python/mover-dst/src/moved.py",
            "code/packages/python/mover-src/src/moved.py",
            "code/packages/python/umlaut/src/\u{00FC}.py",
        ])
    let names = ["mover-dst", "mover-src", "umlaut", "untouched"]
    let packagePaths = Dictionary(
        uniqueKeysWithValues: names.map { ($0, root + "/code/packages/python/" + $0) }
    )
    let selected = try GitDiff.mapFilesToPackages(
        changedFiles: changed,
        packagePaths: packagePaths,
        repoRoot: root
    )
    #expect(selected == ["mover-dst", "mover-src", "umlaut"])
}

@Test
func changeDetectionRefusesTheWholeDiffForANonPortablePath() throws {
    // A newline in a name. Returning the other paths would silently skip the
    // package that owns this one, so the caller must get nothing and fall
    // back to hash-based detection.
    let root = try makeRepository(
        repositoryStream(
            extra: #"""
                commit refs/heads/main
                committer t <t@example.invalid> 2 +0000
                data 5
                odder
                M 100644 inline "code/packages/python/newline/src/line\nbreak.py"
                data 2
                x


                """#))
    defer { try? FileManager.default.removeItem(atPath: root) }

    #expect(GitDiff.getChangedFiles(repoRoot: root, diffBase: "HEAD~2").isEmpty)
}
