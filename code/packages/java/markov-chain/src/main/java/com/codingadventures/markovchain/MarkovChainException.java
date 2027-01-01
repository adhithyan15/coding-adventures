package com.codingadventures.markovchain;

/** Closed exception hierarchy with static payload-blind diagnostics. */
public abstract sealed class MarkovChainException extends RuntimeException
    permits MarkovChainException.InvalidOrderException,
        MarkovChainException.InvalidSmoothingException,
        MarkovChainException.InvalidLengthException,
        MarkovChainException.InvalidDrawException,
        MarkovChainException.SeedTooShortException,
        MarkovChainException.UnknownStateException,
        MarkovChainException.NotErgodicException,
        MarkovChainException.ResourceLimitExceededException {

    private static final long serialVersionUID = 1L;
    private final ErrorKind kind;

    protected MarkovChainException(ErrorKind kind, String message) {
        super(message);
        this.kind = kind;
    }

    public ErrorKind kind() {
        return kind;
    }

    public static final class InvalidOrderException extends MarkovChainException {
        private static final long serialVersionUID = 1L;

        public InvalidOrderException() {
            super(ErrorKind.INVALID_ORDER, Messages.INVALID_ORDER);
        }
    }

    public static final class InvalidSmoothingException extends MarkovChainException {
        private static final long serialVersionUID = 1L;

        public InvalidSmoothingException() {
            super(ErrorKind.INVALID_SMOOTHING, Messages.INVALID_SMOOTHING);
        }
    }

    public static final class InvalidLengthException extends MarkovChainException {
        private static final long serialVersionUID = 1L;

        public InvalidLengthException() {
            super(ErrorKind.INVALID_LENGTH, Messages.INVALID_LENGTH);
        }
    }

    public static final class InvalidDrawException extends MarkovChainException {
        private static final long serialVersionUID = 1L;

        public InvalidDrawException() {
            super(ErrorKind.INVALID_DRAW, Messages.INVALID_DRAW);
        }
    }

    public static final class SeedTooShortException extends MarkovChainException {
        private static final long serialVersionUID = 1L;

        public SeedTooShortException() {
            super(ErrorKind.SEED_TOO_SHORT, Messages.SEED_TOO_SHORT);
        }
    }

    public static final class UnknownStateException extends MarkovChainException {
        private static final long serialVersionUID = 1L;

        public UnknownStateException() {
            super(ErrorKind.UNKNOWN_STATE, Messages.UNKNOWN_STATE);
        }
    }

    public static final class NotErgodicException extends MarkovChainException {
        private static final long serialVersionUID = 1L;

        public NotErgodicException() {
            super(ErrorKind.NOT_ERGODIC, Messages.NOT_ERGODIC);
        }
    }

    public static final class ResourceLimitExceededException extends MarkovChainException {
        private static final long serialVersionUID = 1L;

        public ResourceLimitExceededException() {
            super(ErrorKind.RESOURCE_LIMIT_EXCEEDED, Messages.RESOURCE_LIMIT_EXCEEDED);
        }
    }
}
