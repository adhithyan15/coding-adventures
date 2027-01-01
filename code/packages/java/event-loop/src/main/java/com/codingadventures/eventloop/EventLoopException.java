package com.codingadventures.eventloop;

/** Closed exception hierarchy with static payload-blind diagnostics. */
public abstract sealed class EventLoopException extends RuntimeException
    permits EventLoopException.InvalidBudgetException,
        EventLoopException.MaxSourcesExceededException,
        EventLoopException.MaxHandlersExceededException,
        EventLoopException.MaxQueueExceededException,
        EventLoopException.IterationBudgetExceededException,
        EventLoopException.InvalidInputException {

    private static final long serialVersionUID = 1L;
    private final ErrorKind kind;

    protected EventLoopException(ErrorKind kind, String message) {
        super(message);
        this.kind = kind;
    }

    public ErrorKind kind() {
        return kind;
    }

    public static final class InvalidBudgetException extends EventLoopException {
        private static final long serialVersionUID = 1L;

        public InvalidBudgetException() {
            super(ErrorKind.INVALID_BUDGET, Messages.INVALID_BUDGET);
        }
    }

    public static final class MaxSourcesExceededException extends EventLoopException {
        private static final long serialVersionUID = 1L;

        public MaxSourcesExceededException() {
            super(ErrorKind.MAX_SOURCES_EXCEEDED, Messages.MAX_SOURCES_EXCEEDED);
        }
    }

    public static final class MaxHandlersExceededException extends EventLoopException {
        private static final long serialVersionUID = 1L;

        public MaxHandlersExceededException() {
            super(ErrorKind.MAX_HANDLERS_EXCEEDED, Messages.MAX_HANDLERS_EXCEEDED);
        }
    }

    public static final class MaxQueueExceededException extends EventLoopException {
        private static final long serialVersionUID = 1L;

        public MaxQueueExceededException() {
            super(ErrorKind.MAX_QUEUE_EXCEEDED, Messages.MAX_QUEUE_EXCEEDED);
        }
    }

    public static final class IterationBudgetExceededException extends EventLoopException {
        private static final long serialVersionUID = 1L;

        public IterationBudgetExceededException() {
            super(ErrorKind.ITERATION_BUDGET_EXCEEDED, Messages.ITERATION_BUDGET_EXCEEDED);
        }
    }

    public static final class InvalidInputException extends EventLoopException {
        private static final long serialVersionUID = 1L;

        public InvalidInputException() {
            super(ErrorKind.INVALID_INPUT, Messages.INVALID_INPUT);
        }
    }
}
