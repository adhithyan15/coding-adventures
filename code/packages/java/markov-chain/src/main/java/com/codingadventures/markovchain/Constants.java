package com.codingadventures.markovchain;

/** Centralized DT28 Markov-chain bounds and numerical tolerances. */
public final class Constants {
    public static final int MIN_ORDER = 1;
    public static final int MAX_ORDER = 32;
    public static final int MAX_STATES = 4096;
    public static final int MAX_CONTEXTS = 65_536;
    public static final int MAX_SEQUENCE_LENGTH = 100_000;
    public static final int MAX_GENERATE_LENGTH = 100_000;
    public static final double MIN_SMOOTHING = 0.0;
    public static final double MAX_SMOOTHING = 1.0e6;
    public static final int MAX_POWER_ITERATIONS = 10_000;
    public static final double CONVERGENCE_TOLERANCE = 1.0e-10;
    public static final double ROW_SUM_TOLERANCE = 1.0e-9;
    public static final int MIN_LENGTH = 0;
    public static final double MIN_DRAW = 0.0;
    public static final double MAX_DRAW_EXCLUSIVE = 1.0;
    public static final int APERIODIC_PERIOD = 1;

    private Constants() {}
}
