package com.codingadventures.eventloop

import java.util.concurrent.atomic.AtomicBoolean

enum class ControlFlow {
    CONTINUE,
    EXIT,
}

fun interface EventSource<E> {
    fun poll(): List<E>?
}

fun interface EventHandler<E> {
    fun onEvent(event: E): ControlFlow?
}

class StopHandle internal constructor(
    private val stopped: AtomicBoolean,
) {
    fun stop() {
        stopped.set(true)
    }
}

/** Pure, bounded, authority-free generic event loop (barrier collect -> dispatch -> idle). */
class EventLoop<E>(
    idleHook: (() -> Unit)? = {},
) {
    private val sources = mutableListOf<EventSource<E>>()
    private val handlers = mutableListOf<EventHandler<E>>()
    private val stopped = AtomicBoolean(false)
    private val idleAction: () -> Unit

    init {
        if (idleHook == null) {
            throw EventLoopException.InvalidInputException()
        }
        idleAction = idleHook
    }

    fun addSource(source: EventSource<E>?) {
        if (source == null) {
            throw EventLoopException.InvalidInputException()
        }
        if (sources.size >= Constants.MAX_SOURCES) {
            throw EventLoopException.MaxSourcesExceededException()
        }
        sources.add(source)
    }

    fun onEvent(handler: EventHandler<E>?) {
        if (handler == null) {
            throw EventLoopException.InvalidInputException()
        }
        if (handlers.size >= Constants.MAX_HANDLERS) {
            throw EventLoopException.MaxHandlersExceededException()
        }
        handlers.add(handler)
    }

    fun stopHandle(): StopHandle = StopHandle(stopped)

    fun stop() {
        stopped.set(true)
    }

    fun run() {
        runBounded(Constants.DEFAULT_MAX_ITERATIONS)
    }

    fun runBounded(maxIterations: Int) {
        if (maxIterations < Constants.MIN_ITERATIONS || maxIterations > Constants.MAX_ITERATIONS_LIMIT) {
            throw EventLoopException.InvalidBudgetException()
        }
        stopped.set(false)
        var iter = 0
        while (true) {
            if (stopped.get()) {
                return
            }
            if (iter >= maxIterations) {
                throw EventLoopException.IterationBudgetExceededException()
            }
            val srcSnapshot = sources.toList()
            val hdlSnapshot = handlers.toList()

            val queue = mutableListOf<E>()
            for (src in srcSnapshot) {
                val polled = src.poll() ?: throw EventLoopException.InvalidInputException()
                for (event in polled) {
                    if (queue.size >= Constants.MAX_QUEUE_EVENTS) {
                        throw EventLoopException.MaxQueueExceededException()
                    }
                    queue.add(event)
                }
            }

            for (event in queue) {
                for (handler in hdlSnapshot) {
                    val flow = handler.onEvent(event) ?: throw EventLoopException.InvalidInputException()
                    if (flow == ControlFlow.EXIT) {
                        return
                    }
                }
            }

            if (queue.isEmpty()) {
                idleAction()
            }
            iter += 1
        }
    }
}
