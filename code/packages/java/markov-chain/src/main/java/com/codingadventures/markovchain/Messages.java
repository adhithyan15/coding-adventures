package com.codingadventures.markovchain;

/** Static payload-blind diagnostic messages for DT28 markov-chain. */
public final class Messages {
    public static final String INVALID_ORDER = "Invalid Markov chain order";
    public static final String INVALID_SMOOTHING = "Invalid smoothing parameter";
    public static final String INVALID_LENGTH = "Invalid generation length";
    public static final String INVALID_DRAW = "Invalid sampling draw";
    public static final String SEED_TOO_SHORT = "Seed or context shorter than chain order";
    public static final String UNKNOWN_STATE = "Unknown or invalid state or context";
    public static final String NOT_ERGODIC = "Markov chain is not ergodic";
    public static final String RESOURCE_LIMIT_EXCEEDED = "Markov chain resource limit exceeded";

    private Messages() {}
}
