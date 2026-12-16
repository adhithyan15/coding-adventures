package com.codingadventures.conduitkt

import java.util.concurrent.ExecutionException
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException

// Shared helper for the conduit suites, which run on test-bootstrap's L0 runner
// (no kotlin.test / JUnit). It keeps the 30s hang guard the old class-level
// @Timeout provided: a hung server/dispatch fails the case instead of stalling
// CI toward the multi-hour job limit.

private const val TIMEOUT_SECONDS = 30L

private val watchdog = Executors.newCachedThreadPool { r ->
    Thread(r, "conduit-kt-watchdog").apply { isDaemon = true }
}

/** Runs [body] on a watchdog thread, rethrowing its failure or timing out after 30s. */
internal fun bounded(body: () -> Unit) {
    val f = watchdog.submit { body() }
    try {
        f.get(TIMEOUT_SECONDS, TimeUnit.SECONDS)
    } catch (e: TimeoutException) {
        f.cancel(true)
        throw AssertionError("timed out after ${TIMEOUT_SECONDS}s")
    } catch (e: ExecutionException) {
        throw e.cause ?: e
    }
}
