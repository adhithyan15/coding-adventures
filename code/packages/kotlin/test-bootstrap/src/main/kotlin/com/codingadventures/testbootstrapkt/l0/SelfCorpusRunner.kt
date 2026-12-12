package com.codingadventures.testbootstrapkt.l0

import com.codingadventures.testbootstrapkt.tfv.Tfv
import com.codingadventures.testbootstrapkt.tfv.TfvRecord
import java.io.IOException
import java.io.OutputStream
import java.io.PrintStream
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.Path
import kotlin.system.exitProcess

/**
 * Standalone CLI runner replaying all 85 cases of
 * `code/specs/fixtures/test-bootstrap-v1/cases.tfv` under the TF01 TAP v14
 * protocol (`# tf-lane: kotlin`).
 *
 * Designed to be invoked directly via `java` with all runtime JARs from
 * `gradle-build/runtime-libs` on `-cp` so external checkers like
 * `warrant_negctl.py` execute immediately without Gradle daemon startup overhead.
 */
object SelfCorpusRunner {
    const val CORPUS_REL_PATH: String = "code/specs/fixtures/test-bootstrap-v1/cases.tfv"

    @JvmStatic
    fun main(args: Array<String>) {
        exitProcess(runCli(args, System.out, System.err))
    }

    /** Parses [args], locates `cases.tfv` above the working directory, and executes the self-corpus suite. */
    fun runCli(args: Array<String>, stdout: OutputStream, stderr: PrintStream): Int =
        runCli(args, Path.of("").toAbsolutePath(), stdout, stderr)

    internal fun runCli(
        args: Array<String>,
        startDir: Path,
        stdout: OutputStream,
        stderr: PrintStream,
    ): Int {
        val options =
            try {
                RunOptions.parseArgs(*args)
            } catch (e: IllegalArgumentException) {
                stderr.println("test-bootstrap: ${e.message}")
                stderr.println("usage: SelfCorpusRunner [--seed <u64>] [--sabotage always-pass]")
                return L0Runner.USAGE_EXIT
            }

        val corpusPath =
            try {
                findCorpusPath(startDir)
            } catch (e: IOException) {
                stderr.println("test-bootstrap: ${e.message}")
                return 1
            }

        val records: List<TfvRecord> =
            try {
                val text = Files.readString(corpusPath, StandardCharsets.UTF_8)
                Tfv.parseFile(text)
            } catch (e: Exception) {
                if (e is IOException || e is Tfv.InvalidTfvException) {
                    stderr.println("test-bootstrap: failed loading $CORPUS_REL_PATH: ${e.message}")
                    return 1
                }
                throw e
            }

        val suite = SelfCorpus.buildSuite(records)
        return L0Runner.run(suite, options, stdout, stderr)
    }

    /** Walks up from [startDir] to locate the committed `cases.tfv` fixture. */
    @Throws(IOException::class)
    fun findCorpusPath(startDir: Path): Path {
        var dir: Path? = startDir.toAbsolutePath().normalize()
        while (dir != null) {
            val candidate = dir.resolve(CORPUS_REL_PATH)
            if (Files.isRegularFile(candidate)) {
                return candidate
            }
            dir = dir.parent
        }
        throw IOException("could not find $CORPUS_REL_PATH above $startDir")
    }
}
