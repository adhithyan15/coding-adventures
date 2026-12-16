package com.codingadventures.cowsay

// Thin kotlin.test-shaped helpers over test-bootstrap's expect(...) matchers,
// so the suite runs on the L0 runner with no JUnit or kotlin.test dependency.
import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.expect

fun assertEquals(expected: Any?, actual: Any?, message: String? = null) {
    try {
        expect(actual).toBe(expected)
    } catch (e: BootstrapAssertionError) {
        throw if (message == null) e else BootstrapAssertionError("$message: ${e.message}")
    }
}

fun assertTrue(actual: Boolean) {
    expect(actual).toBeTrue()
}

fun assertNull(actual: Any?) {
    expect(actual).toBeNull()
}

fun assertNotNull(actual: Any?) {
    expect(actual).toBeNotNull()
}

fun assertSame(expected: Any?, actual: Any?) {
    expect(actual).toBeSameAs(expected)
}

fun assertContentEquals(expected: ByteArray, actual: ByteArray) {
    expect(actual).toEqual(expected)
}

/** Returns [actual] as [T], failing the case if it is any other type. */
inline fun <reified T : Any> assertIs(actual: Any?): T {
    expect(actual).toBeInstanceOf<T>()
    return actual as T
}

/** Runs [block]; passes only if it throws exactly a [T] (any other outcome fails the case). */
inline fun <reified T : Throwable> assertFailsWith(block: () -> Unit): T {
    try {
        block()
    } catch (t: Throwable) {
        if (t is T) return t
        throw BootstrapAssertionError("expected ${T::class.java.name}, got ${t::class.java.name}: ${t.message}")
    }
    throw BootstrapAssertionError("expected ${T::class.java.name} but nothing was thrown")
}

/**
 * Replaces JUnit's @TempDir: creates [count] fresh temp directories, runs [body],
 * then deletes each tree (symlinks are removed, never followed) even on failure.
 */
fun withTempDirs(count: Int, body: (List<java.nio.file.Path>) -> Unit) {
    val dirs = mutableListOf<java.nio.file.Path>()
    try {
        repeat(count) { dirs.add(java.nio.file.Files.createTempDirectory("cowsay-test-")) }
        body(dirs)
    } finally {
        dirs.forEach { deleteTree(it) }
    }
}

private fun deleteTree(root: java.nio.file.Path) {
    if (!java.nio.file.Files.exists(root, java.nio.file.LinkOption.NOFOLLOW_LINKS)) return
    java.nio.file.Files.walkFileTree(
        root,
        object : java.nio.file.SimpleFileVisitor<java.nio.file.Path>() {
            override fun visitFile(file: java.nio.file.Path, attrs: java.nio.file.attribute.BasicFileAttributes): java.nio.file.FileVisitResult {
                java.nio.file.Files.delete(file)
                return java.nio.file.FileVisitResult.CONTINUE
            }

            override fun postVisitDirectory(dir: java.nio.file.Path, exc: java.io.IOException?): java.nio.file.FileVisitResult {
                java.nio.file.Files.delete(dir)
                return java.nio.file.FileVisitResult.CONTINUE
            }
        },
    )
}
