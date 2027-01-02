package com.codingadventures.markovchain;

/** Closed error-kind taxonomy matching markov-chain-v1. */
public enum ErrorKind {
    INVALID_ORDER("invalidOrder"),
    INVALID_SMOOTHING("invalidSmoothing"),
    INVALID_LENGTH("invalidLength"),
    INVALID_DRAW("invalidDraw"),
    SEED_TOO_SHORT("seedTooShort"),
    UNKNOWN_STATE("unknownState"),
    NOT_ERGODIC("notErgodic"),
    RESOURCE_LIMIT_EXCEEDED("resourceLimitExceeded");

    private final String wireName;

    ErrorKind(String wireName) {
        this.wireName = wireName;
    }

    public String wireName() {
        return wireName;
    }
}
