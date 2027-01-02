package com.codingadventures.eventloop;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;

/** Pure, bounded, authority-free generic event loop (barrier collect -> dispatch -> idle). */
public final class EventLoop<E> {
    public enum ControlFlow {
        CONTINUE,
        EXIT
    }

    @FunctionalInterface
    public interface EventSource<E> {
        List<E> poll();
    }

    @FunctionalInterface
    public interface EventHandler<E> {
        ControlFlow onEvent(E event);
    }

    public static final class StopHandle {
        private final AtomicBoolean stopped;

        private StopHandle(AtomicBoolean stopped) {
            this.stopped = stopped;
        }

        public void stop() {
            stopped.set(true);
        }
    }

    private final List<EventSource<E>> sources = new ArrayList<>();
    private final List<EventHandler<E>> handlers = new ArrayList<>();
    private final AtomicBoolean stopped = new AtomicBoolean(false);
    private final Runnable idleHook;

    public EventLoop() {
        this(() -> {});
    }

    public EventLoop(Runnable idleHook) {
        if (idleHook == null) {
            throw new EventLoopException.InvalidInputException();
        }
        this.idleHook = idleHook;
    }

    public void addSource(EventSource<E> source) {
        if (source == null) {
            throw new EventLoopException.InvalidInputException();
        }
        if (sources.size() >= Constants.MAX_SOURCES) {
            throw new EventLoopException.MaxSourcesExceededException();
        }
        sources.add(source);
    }

    public void onEvent(EventHandler<E> handler) {
        if (handler == null) {
            throw new EventLoopException.InvalidInputException();
        }
        if (handlers.size() >= Constants.MAX_HANDLERS) {
            throw new EventLoopException.MaxHandlersExceededException();
        }
        handlers.add(handler);
    }

    public StopHandle stopHandle() {
        return new StopHandle(stopped);
    }

    public void stop() {
        stopped.set(true);
    }

    public void run() {
        runBounded(Constants.DEFAULT_MAX_ITERATIONS);
    }

    public void runBounded(int maxIterations) {
        if (maxIterations < Constants.MIN_ITERATIONS || maxIterations > Constants.MAX_ITERATIONS_LIMIT) {
            throw new EventLoopException.InvalidBudgetException();
        }
        stopped.set(false);
        int iter = 0;
        while (true) {
            if (stopped.get()) {
                return;
            }
            if (iter >= maxIterations) {
                throw new EventLoopException.IterationBudgetExceededException();
            }
            List<EventSource<E>> srcSnapshot = List.copyOf(sources);
            List<EventHandler<E>> hdlSnapshot = List.copyOf(handlers);

            List<E> queue = new ArrayList<>();
            for (EventSource<E> src : srcSnapshot) {
                List<E> polled = src.poll();
                if (polled == null) {
                    throw new EventLoopException.InvalidInputException();
                }
                for (E event : polled) {
                    if (queue.size() >= Constants.MAX_QUEUE_EVENTS) {
                        throw new EventLoopException.MaxQueueExceededException();
                    }
                    queue.add(event);
                }
            }

            for (E event : queue) {
                for (EventHandler<E> handler : hdlSnapshot) {
                    ControlFlow flow = handler.onEvent(event);
                    if (flow == null) {
                        throw new EventLoopException.InvalidInputException();
                    }
                    if (flow == ControlFlow.EXIT) {
                        return;
                    }
                }
            }

            if (queue.isEmpty()) {
                idleHook.run();
            }
            iter += 1;
        }
    }
}
