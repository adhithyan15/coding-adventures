package com.codingadventures.statemachine;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * Cases run on test-bootstrap's L0 runner (no JUnit).
 */
public final class StateMachineTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        add(suite, "dfaProcessesTracesActsAndPreservesStateDuringAcceptanceQueries", StateMachineTest::dfaProcessesTracesActsAndPreservesStateDuringAcceptanceQueries);
        add(suite, "dfaValidatesCompletenessReachabilityAndVisualizations", StateMachineTest::dfaValidatesCompletenessReachabilityAndVisualizations);
        add(suite, "nfaClosesEpsilonEdgesAndConvertsToAnEquivalentDfa", StateMachineTest::nfaClosesEpsilonEdgesAndConvertsToAnEquivalentDfa);
        add(suite, "minimizationRemovesUnreachableAndEquivalentStates", StateMachineTest::minimizationRemovesUnreachableAndEquivalentStates);
        add(suite, "pdaRecognizesBalancedParenthesesAndRecordsItsStack", StateMachineTest::pdaRecognizesBalancedParenthesesAndRecordsItsStack);
        add(suite, "modalMachineSwitchesResetsAndRejectsUnknownTriggers", StateMachineTest::modalMachineSwitchesResetsAndRejectsUnknownTriggers);
        add(suite, "rejectsInvalidDefinitionsAndExercisesFailureBoundaries", StateMachineTest::rejectsInvalidDefinitionsAndExercisesFailureBoundaries);
    }

    private static void add(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Throwable t) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "unexpected " + t);
            }
        });
    }

    /** Asserts the action throws {@code type} (or a subtype) and returns the exception. */
    private static <T extends Throwable> T thrown(Class<T> type, Expect.ThrowingRunnable action) {
        try {
            action.run();
        } catch (Throwable t) {
            expect(t).toBeInstanceOf(type);
            return type.cast(t);
        }
        throw new BootstrapAssertionError("expected " + type.getName() + " but nothing was thrown");
    }

    static void dfaProcessesTracesActsAndPreservesStateDuringAcceptanceQueries() {
        List<String> effects = new ArrayList<>();
        Dfa machine = new Dfa(
                Set.of("locked", "unlocked"),
                Set.of("coin", "push"),
                Map.of(
                        new TransitionKey("locked", "coin"), "unlocked",
                        new TransitionKey("locked", "push"), "locked",
                        new TransitionKey("unlocked", "coin"), "unlocked",
                        new TransitionKey("unlocked", "push"), "locked"),
                "locked",
                Set.of("unlocked"),
                Map.of(
                        new TransitionKey("locked", "coin"),
                        new TransitionAction("unlock", (source, event, target) -> effects.add(source + event + target))));

        expect(machine.process("coin")).toBe("unlocked");
        expect(effects).toBe(List.of("lockedcoinunlocked"));
        expect(machine.trace()).toBe(List.of(new TransitionRecord("locked", "coin", "unlocked", "unlock")));
        expect(machine.accepts(List.of("push"))).toBeFalse();
        expect(machine.currentState()).toBe("unlocked");
        expect(machine.processSequence(List.of("push", "coin")).size()).toBe(2);
        expect(machine.isAccepting()).toBeTrue();
        machine.reset();
        expect(machine.currentState()).toBe("locked");
        expect(machine.trace().isEmpty()).toBeTrue();
        thrown(IllegalArgumentException.class, () -> machine.process("bogus"));
    }

    static void dfaValidatesCompletenessReachabilityAndVisualizations() {
        Dfa incomplete = new Dfa(
                Set.of("start", "accept", "orphan"),
                Set.of("a", "b"),
                Map.of(new TransitionKey("start", "a"), "accept"),
                "start",
                Set.of("accept"));

        expect(incomplete.reachableStates()).toBe(Set.of("start", "accept"));
        expect(incomplete.isComplete()).toBeFalse();
        expect(incomplete.validate().stream().anyMatch(message -> message.contains("orphan"))).toBeTrue();
        expect(incomplete.validate().stream().anyMatch(message -> message.contains("missing"))).toBeTrue();
        expect(incomplete.toTable().get(0)).toBe(List.of("State", "a", "b"));
        expect(incomplete.toAscii().contains("start")).toBeTrue();
        expect(incomplete.toDot().contains("doublecircle")).toBeTrue();

        thrown(IllegalArgumentException.class, () -> new Dfa(Set.of(), Set.of("a"), Map.of(), "x", Set.of()));
        thrown(IllegalArgumentException.class, () -> new Dfa(Set.of("x"), Set.of("a"), Map.of(), "y", Set.of()));
        thrown(IllegalArgumentException.class, () -> new Dfa(Set.of("x"), Set.of("a"), Map.of(), "x", Set.of("y")));
        thrown(IllegalArgumentException.class, () -> new Dfa(
                        Set.of("x"),
                        Set.of("a"),
                        Map.of(new TransitionKey("x", "b"), "x"),
                        "x",
                        Set.of()));
    }

    static void nfaClosesEpsilonEdgesAndConvertsToAnEquivalentDfa() {
        Nfa nfa = containsAbNfa();
        expect(nfa.currentStates()).toBe(Set.of("q0", "q1"));
        expect(nfa.epsilonClosure(Set.of("q0"))).toBe(Set.of("q0", "q1"));
        expect(nfa.process("a")).toBe(Set.of("q1", "q2"));
        expect(nfa.processSequence(List.of("b")).size()).toBe(1);
        expect(nfa.isAccepting()).toBeTrue();
        expect(nfa.accepts(List.of("a", "b"))).toBeTrue();
        expect(nfa.accepts(List.of("b", "b"))).toBeFalse();
        expect(nfa.toDot().contains("ε")).toBeTrue();

        Dfa dfa = nfa.toDfa();
        for (List<String> sample : List.of(
                List.<String>of(),
                List.of("a"),
                List.of("a", "a"),
                List.of("a", "b"),
                List.of("b", "a", "b"))) {
            expect(dfa.accepts(sample)).toBe(nfa.accepts(sample));
        }
        thrown(IllegalArgumentException.class, () -> nfa.process("z"));
    }

    static void minimizationRemovesUnreachableAndEquivalentStates() {
        Dfa dfa = new Dfa(
                Set.of("a", "b", "c", "dead"),
                Set.of("0", "1"),
                Map.of(
                        new TransitionKey("a", "0"), "b",
                        new TransitionKey("a", "1"), "c",
                        new TransitionKey("b", "0"), "b",
                        new TransitionKey("b", "1"), "b",
                        new TransitionKey("c", "0"), "b",
                        new TransitionKey("c", "1"), "b",
                        new TransitionKey("dead", "0"), "dead",
                        new TransitionKey("dead", "1"), "dead"),
                "a",
                Set.of("b", "c"));

        Dfa minimized = DfaMinimizer.minimize(dfa);
        expect(minimized.states().size()).toBe(2);
        for (List<String> sample : List.of(List.<String>of(), List.of("0"), List.of("1"), List.of("1", "1"))) {
            expect(minimized.accepts(sample)).toBe(dfa.accepts(sample));
        }
    }

    static void pdaRecognizesBalancedParenthesesAndRecordsItsStack() {
        PushdownAutomaton pda = balancedParenthesesPda();
        expect(pda.accepts(List.of("(", ")"))).toBeTrue();
        expect(pda.accepts(List.of("(", "(", ")", ")"))).toBeTrue();
        expect(pda.accepts(List.of("(", "(", ")"))).toBeFalse();
        expect(pda.accepts(List.of(")"))).toBeFalse();

        pda.reset();
        expect(pda.process("(")).toBe("scan");
        expect(pda.stack()).toBe(List.of("$", "("));
        List<PdaTraceEntry> completed = pda.processSequence(List.of(")"));
        expect(completed.size()).toBe(2);
        expect(completed.get(0).stackPush()).toBe(List.of());
        expect(completed.get(1).stackAfter()).toBe(List.of());
        expect(pda.currentState()).toBe("accept");
        expect(pda.stack()).toBe(List.of());
        expect(pda.trace().isEmpty()).toBeFalse();
        thrown(IllegalStateException.class, () -> pda.process("("));
    }

    static void modalMachineSwitchesResetsAndRejectsUnknownTriggers() {
        Dfa data = loopingDfa("data", "char");
        Dfa tag = loopingDfa("tag", "name");
        ModalStateMachine modal = new ModalStateMachine(
                Map.of("DATA", data, "TAG", tag),
                Map.of(
                        new ModeTransitionKey("DATA", "open"), "TAG",
                        new ModeTransitionKey("TAG", "close"), "DATA"),
                "DATA");

        expect(modal.process("char")).toBe("data");
        expect(modal.switchMode("open")).toBe("TAG");
        expect(modal.process("name")).toBe("tag");
        expect(modal.activeMachine()).toBe(tag);
        expect(modal.modeTrace().size()).toBe(1);
        modal.reset();
        expect(modal.currentMode()).toBe("DATA");
        expect(modal.modeTrace().isEmpty()).toBeTrue();
        thrown(IllegalArgumentException.class, () -> modal.switchMode("missing"));
        thrown(IllegalArgumentException.class, () -> new ModalStateMachine(Map.of("DATA", data), Map.of(), "MISSING"));
    }

    static void rejectsInvalidDefinitionsAndExercisesFailureBoundaries() {
        thrown(IllegalArgumentException.class, () -> new TransitionKey(null, "x"));
        thrown(IllegalArgumentException.class, () -> new ModeTransitionKey("m", null));
        thrown(IllegalArgumentException.class, () -> new TransitionAction("", (a, b, c) -> {}));
        thrown(IllegalArgumentException.class, () -> new PdaTransition("s", null, "$", "s", null));

        Dfa incomplete = new Dfa(
                Set.of("s"), Set.of("a", "b"), Map.of(new TransitionKey("s", "a"), "s"), "s", Set.of());
        expect(loopingDfa("s", "a").isComplete()).toBeTrue();
        expect(incomplete.accepts(List.of("b"))).toBeFalse();
        expect(incomplete.accepts(List.of("z"))).toBeFalse();
        thrown(IllegalStateException.class, () -> incomplete.process("b"));
        thrown(IllegalArgumentException.class, () -> new Dfa(
                        Set.of("s"),
                        Set.of("a"),
                        Map.of(new TransitionKey("s", "a"), "s"),
                        "s",
                        Set.of(),
                        Map.of(new TransitionKey("s", "b"), new TransitionAction("bad", (a, b, c) -> {}))));
        expect(DfaMinimizer.minimize(incomplete).isComplete()).toBeFalse();
        Dfa traceBounded = new Dfa(
                Set.of("s"),
                Set.of("a"),
                Map.of(new TransitionKey("s", "a"), "s"),
                "s",
                Set.of(),
                Map.of(),
                1);
        traceBounded.process("a");
        thrown(IllegalStateException.class, () -> traceBounded.process("a"));

        thrown(IllegalArgumentException.class, () -> new Nfa(Set.of(), Set.of("a"), Map.of(), "s", Set.of()));
        thrown(IllegalArgumentException.class, () -> new Nfa(Set.of("s"), Set.of(Nfa.EPSILON), Map.of(), "s", Set.of()));
        thrown(IllegalArgumentException.class, () -> new Nfa(Set.of("s"), Set.of("a"), Map.of(), "x", Set.of()));
        thrown(IllegalArgumentException.class, () -> new Nfa(
                        Set.of("s"),
                        Set.of("a"),
                        Map.of(new TransitionKey("s", "b"), Set.of("s")),
                        "s",
                        Set.of()));
        Nfa nfa = containsAbNfa();
        thrown(IllegalArgumentException.class, () -> nfa.epsilonClosure(Set.of("missing")));
        expect(nfa.accepts(List.of("z"))).toBeFalse();
        nfa.process("a");
        nfa.reset();
        expect(nfa.trace().isEmpty()).toBeTrue();
        Nfa collisionNfa = subsetCollisionNfa(16, 16);
        expect(collisionNfa.toDfa().states().size()).toBe(4);
        thrown(IllegalStateException.class, () -> subsetCollisionNfa(2, 16).toDfa());
        Nfa boundedTraceNfa = subsetCollisionNfa(16, 1);
        boundedTraceNfa.process("x");
        thrown(IllegalStateException.class, () -> boundedTraceNfa.process("x"));
        Nfa boundedTraceCells = new Nfa(
                Set.of("a", "b"),
                Set.of("x"),
                Map.of(
                        new TransitionKey("a", "x"), Set.of("a", "b"),
                        new TransitionKey("b", "x"), Set.of("a", "b")),
                "a",
                Set.of(),
                16,
                16,
                5);
        boundedTraceCells.process("x");
        thrown(IllegalStateException.class, () -> boundedTraceCells.process("x"));

        thrown(IllegalArgumentException.class, () -> new PushdownAutomaton(Set.of(), Set.of(), Set.of("$"), List.of(), "s", "$", Set.of()));
        thrown(IllegalArgumentException.class, () -> new PushdownAutomaton(Set.of("s"), Set.of(), Set.of("$"), List.of(), "x", "$", Set.of()));
        PdaTransition duplicate = new PdaTransition("s", "x", "$", "s", List.of("$"));
        thrown(IllegalArgumentException.class, () -> new PushdownAutomaton(
                        Set.of("s"), Set.of("x"), Set.of("$"), List.of(duplicate, duplicate), "s", "$", Set.of()));
        thrown(IllegalArgumentException.class, () -> new PushdownAutomaton(
                        Set.of("s"),
                        Set.of("x"),
                        Set.of("$"),
                        List.of(new PdaTransition("s", "bad", "$", "s", List.of("$"))),
                        "s",
                        "$",
                        Set.of()));
        PushdownAutomaton pda = balancedParenthesesPda();
        thrown(IllegalArgumentException.class, () -> pda.process("bad"));
        thrown(IllegalStateException.class, () -> pda.process(")"));

        PdaTransition consume = new PdaTransition("s", "x", "$", "s", List.of("$"));
        PdaTransition epsilonCycle = new PdaTransition("s", null, "$", "s", List.of("$"));
        PushdownAutomaton cyclic = new PushdownAutomaton(
                Set.of("s"), Set.of("x"), Set.of("$"), List.of(consume, epsilonCycle), "s", "$", Set.of());
        expect(cyclic.accepts(List.of())).toBeFalse();
        thrown(IllegalStateException.class, () -> cyclic.processSequence(List.of("x")));

        PdaTransition grow = new PdaTransition("s", null, "$", "s", List.of("$", "$"));
        PushdownAutomaton growing = new PushdownAutomaton(
                Set.of("s"),
                Set.of("x"),
                Set.of("$"),
                List.of(consume, grow),
                "s",
                "$",
                Set.of(),
                4,
                16);
        thrown(IllegalStateException.class, () -> growing.processSequence(List.of("x")));

        thrown(IllegalArgumentException.class, () -> new ModalStateMachine(Map.of(), Map.of(), "x"));
        thrown(IllegalArgumentException.class, () -> new ModalStateMachine(
                        Map.of("m", loopingDfa("s", "x")),
                        Map.of(new ModeTransitionKey("m", "go"), "missing"),
                        "m"));
        Dfa first = loopingDfa("first", "stay");
        Dfa second = new Dfa(
                Set.of("fresh", "used"),
                Set.of("advance"),
                Map.of(
                        new TransitionKey("fresh", "advance"), "used",
                        new TransitionKey("used", "advance"), "used"),
                "fresh",
                Set.of());
        ModalStateMachine resetting = new ModalStateMachine(
                Map.of("ONE", first, "TWO", second),
                Map.of(
                        new ModeTransitionKey("ONE", "next"), "TWO",
                        new ModeTransitionKey("TWO", "back"), "ONE"),
                "ONE");
        resetting.switchMode("next");
        resetting.process("advance");
        resetting.switchMode("back");
        resetting.switchMode("next");
        expect(resetting.activeMachine().currentState()).toBe("fresh");
    }

    private static Nfa subsetCollisionNfa(int maxDfaStates, int maxTraceEntries) {
        return new Nfa(
                Set.of("s", "a,b", "a", "b"),
                Set.of("x", "y"),
                Map.of(
                        new TransitionKey("s", "x"), Set.of("a,b"),
                        new TransitionKey("s", "y"), Set.of("a", "b")),
                "s",
                Set.of("a,b"),
                maxDfaStates,
                maxTraceEntries);
    }

    private static Nfa containsAbNfa() {
        return new Nfa(
                Set.of("q0", "q1", "q2"),
                Set.of("a", "b"),
                Map.of(
                        new TransitionKey("q0", Nfa.EPSILON), Set.of("q1"),
                        new TransitionKey("q1", "a"), Set.of("q1", "q2"),
                        new TransitionKey("q1", "b"), Set.of("q1"),
                        new TransitionKey("q2", "b"), Set.of("q2")),
                "q0",
                Set.of("q2"));
    }

    private static PushdownAutomaton balancedParenthesesPda() {
        return new PushdownAutomaton(
                Set.of("scan", "accept"),
                Set.of("(", ")"),
                Set.of("$", "("),
                List.of(
                        new PdaTransition("scan", "(", "$", "scan", List.of("$", "(")),
                        new PdaTransition("scan", "(", "(", "scan", List.of("(", "(")),
                        new PdaTransition("scan", ")", "(", "scan", List.of()),
                        new PdaTransition("scan", null, "$", "accept", List.of())),
                "scan",
                "$",
                Set.of("accept"));
    }

    private static Dfa loopingDfa(String state, String event) {
        return new Dfa(
                Set.of(state),
                Set.of(event),
                Map.of(new TransitionKey(state, event), state),
                state,
                Set.of(state));
    }
}
