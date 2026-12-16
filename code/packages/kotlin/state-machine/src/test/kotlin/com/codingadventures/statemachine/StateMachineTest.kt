// Test suite for state-machine.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.statemachine

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

private fun containsAbNfa() = Nfa(
    states = setOf("q0", "q1", "q2"),
    alphabet = setOf("a", "b"),
    transitions = mapOf(
        TransitionKey("q0", Nfa.EPSILON) to setOf("q1"),
        TransitionKey("q1", "a") to setOf("q1", "q2"),
        TransitionKey("q1", "b") to setOf("q1"),
        TransitionKey("q2", "b") to setOf("q2"),
    ),
    initial = "q0",
    accepting = setOf("q2"),
)

private fun subsetCollisionNfa(maxDfaStates: Int, maxTraceEntries: Int) = Nfa(
    states = setOf("s", "a,b", "a", "b"),
    alphabet = setOf("x", "y"),
    transitions = mapOf(
        TransitionKey("s", "x") to setOf("a,b"),
        TransitionKey("s", "y") to setOf("a", "b"),
    ),
    initial = "s",
    accepting = setOf("a,b"),
    maxDfaStates = maxDfaStates,
    maxTraceEntries = maxTraceEntries,
)

private fun balancedParenthesesPda() = PushdownAutomaton(
    states = setOf("scan", "accept"),
    inputAlphabet = setOf("(", ")"),
    stackAlphabet = setOf("$", "("),
    transitions = listOf(
        PdaTransition("scan", "(", "$", "scan", listOf("$", "(")),
        PdaTransition("scan", "(", "(", "scan", listOf("(", "(")),
        PdaTransition("scan", ")", "(", "scan", emptyList()),
        PdaTransition("scan", null, "$", "accept", emptyList()),
    ),
    initial = "scan",
    initialStackSymbol = "$",
    accepting = setOf("accept"),
)

private fun loopingDfa(state: String, event: String) = Dfa(
    states = setOf(state),
    alphabet = setOf(event),
    transitions = mapOf(TransitionKey(state, event) to state),
    initial = state,
    accepting = setOf(state),
)

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("state-machine/dfa-processes-traces-acts-and-preserves-state-during-acceptance-queries") {
        val effects = mutableListOf<String>()
        val machine = Dfa(
            states = setOf("locked", "unlocked"),
            alphabet = setOf("coin", "push"),
            transitions = mapOf(
                TransitionKey("locked", "coin") to "unlocked",
                TransitionKey("locked", "push") to "locked",
                TransitionKey("unlocked", "coin") to "unlocked",
                TransitionKey("unlocked", "push") to "locked",
            ),
            initial = "locked",
            accepting = setOf("unlocked"),
            actions = mapOf(
                TransitionKey("locked", "coin") to TransitionAction("unlock") { source, event, target ->
                    effects += source + event + target
                },
            ),
        )

        expect(machine.process("coin")).toBe("unlocked")
        expect(effects).toBe(listOf("lockedcoinunlocked"))
        expect(machine.trace).toBe(listOf(TransitionRecord("locked", "coin", "unlocked", "unlock")))
        expect(machine.accepts(listOf("push"))).toBeFalse()
        expect(machine.currentState).toBe("unlocked")
        expect(machine.processSequence(listOf("push", "coin")).size).toBe(2)
        expect(machine.isAccepting).toBeTrue()
        machine.reset()
        expect(machine.currentState).toBe("locked")
        expect(machine.trace.isEmpty()).toBeTrue()
        expectThrown { machine.process("bogus") }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("state-machine/dfa-validates-completeness-reachability-and-visualizations") {
        val incomplete = Dfa(
            states = setOf("start", "accept", "orphan"),
            alphabet = setOf("a", "b"),
            transitions = mapOf(TransitionKey("start", "a") to "accept"),
            initial = "start",
            accepting = setOf("accept"),
        )
        expect(incomplete.reachableStates()).toBe(setOf("start", "accept"))
        expect(incomplete.isComplete).toBeFalse()
        expect(incomplete.validate().any { "orphan" in it }).toBeTrue()
        expect(incomplete.validate().any { "missing" in it }).toBeTrue()
        expect(incomplete.toTable().first()).toBe(listOf("State", "a", "b"))
        expect("start" in incomplete.toAscii()).toBeTrue()
        expect("doublecircle" in incomplete.toDot()).toBeTrue()

        expectThrown { Dfa(emptySet(), setOf("a"), emptyMap(), "x", emptySet()) }.toThrow<IllegalArgumentException>()
        expectThrown { Dfa(setOf("x"), setOf("a"), emptyMap(), "y", emptySet()) }.toThrow<IllegalArgumentException>()
        expectThrown { Dfa(setOf("x"), setOf("a"), emptyMap(), "x", setOf("y")) }.toThrow<IllegalArgumentException>()
        expectThrown {
            Dfa(setOf("x"), setOf("a"), mapOf(TransitionKey("x", "b") to "x"), "x", emptySet())
        }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("state-machine/nfa-closes-epsilon-edges-and-converts-to-an-equivalent-dfa") {
        val nfa = containsAbNfa()
        expect(nfa.currentStates).toBe(setOf("q0", "q1"))
        expect(nfa.epsilonClosure(setOf("q0"))).toBe(setOf("q0", "q1"))
        expect(nfa.process("a")).toBe(setOf("q1", "q2"))
        val expectedTrace = NfaTraceEntry(setOf("q0", "q1"), "a", setOf("q1", "q2"))
        expect(nfa.trace.first()).toBe(expectedTrace)
        expect(nfa.trace.first().hashCode()).toBe(expectedTrace.hashCode())
        expect("NfaTraceEntry" in expectedTrace.toString()).toBeTrue()
        expect(nfa.processSequence(listOf("b")).size).toBe(1)
        expect(nfa.isAccepting).toBeTrue()
        expect(nfa.accepts(listOf("a", "b"))).toBeTrue()
        expect(nfa.accepts(listOf("b", "b"))).toBeFalse()
        expect("ε" in nfa.toDot()).toBeTrue()
        val dfa = nfa.toDfa()
        val samples = listOf(emptyList(), listOf("a"), listOf("a", "a"), listOf("a", "b"), listOf("b", "a", "b"))
        for (sample in samples) expect(dfa.accepts(sample)).toBe(nfa.accepts(sample))
        expectThrown { nfa.process("z") }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("state-machine/minimization-removes-unreachable-and-equivalent-states") {
        val dfa = Dfa(
            states = setOf("a", "b", "c", "dead"),
            alphabet = setOf("0", "1"),
            transitions = mapOf(
                TransitionKey("a", "0") to "b",
                TransitionKey("a", "1") to "c",
                TransitionKey("b", "0") to "b",
                TransitionKey("b", "1") to "b",
                TransitionKey("c", "0") to "b",
                TransitionKey("c", "1") to "b",
                TransitionKey("dead", "0") to "dead",
                TransitionKey("dead", "1") to "dead",
            ),
            initial = "a",
            accepting = setOf("b", "c"),
        )
        val minimized = DfaMinimizer.minimize(dfa)
        expect(minimized.states.size).toBe(2)
        val samples = listOf(emptyList(), listOf("0"), listOf("1"), listOf("1", "1"))
        for (sample in samples) expect(minimized.accepts(sample)).toBe(dfa.accepts(sample))
        Verdict.Pass
    }

    suite.add("state-machine/pda-recognizes-balanced-parentheses-and-records-its-stack") {
        val pda = balancedParenthesesPda()
        expect(pda.accepts(listOf("(", ")"))).toBeTrue()
        expect(pda.accepts(listOf("(", "(", ")", ")"))).toBeTrue()
        expect(pda.accepts(listOf("(", "(", ")"))).toBeFalse()
        expect(pda.accepts(listOf(")"))).toBeFalse()
        pda.reset()
        expect(pda.process("(")).toBe("scan")
        expect(pda.stack).toBe(listOf("$", "("))
        val completed = pda.processSequence(listOf(")"))
        expect(completed.size).toBe(2)
        expect(completed.first().stackPush.isEmpty()).toBeTrue()
        expect(completed.last().stackAfter.isEmpty()).toBeTrue()
        val expectedTrace = PdaTraceEntry("scan", null, "$", "accept", emptyList(), emptyList())
        expect(completed.last()).toBe(expectedTrace)
        expect(completed.last().hashCode()).toBe(expectedTrace.hashCode())
        expect("PdaTraceEntry" in expectedTrace.toString()).toBeTrue()
        expect(pda.currentState).toBe("accept")
        expect(pda.stack.isEmpty()).toBeTrue()
        expect(pda.trace.isNotEmpty()).toBeTrue()
        expectThrown { pda.process("(") }.toThrow<IllegalStateException>()
        Verdict.Pass
    }

    suite.add("state-machine/modal-machine-switches-resets-and-rejects-unknown-triggers") {
        val data = loopingDfa("data", "char")
        val tag = loopingDfa("tag", "name")
        val modal = ModalStateMachine(
            modes = mapOf("DATA" to data, "TAG" to tag),
            modeTransitions = mapOf(
                ModeTransitionKey("DATA", "open") to "TAG",
                ModeTransitionKey("TAG", "close") to "DATA",
            ),
            initialMode = "DATA",
        )
        expect(modal.process("char")).toBe("data")
        expect(modal.switchMode("open")).toBe("TAG")
        expect(modal.process("name")).toBe("tag")
        expect(modal.activeMachine).toBe(tag)
        expect(modal.modeTrace.size).toBe(1)
        modal.reset()
        expect(modal.currentMode).toBe("DATA")
        expect(modal.modeTrace.isEmpty()).toBeTrue()
        expectThrown { modal.switchMode("missing") }.toThrow<IllegalArgumentException>()
        expectThrown { ModalStateMachine(mapOf("DATA" to data), emptyMap(), "MISSING") }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("state-machine/bounds-expansion-history-and-definitions") {
        val bounded = Dfa(
            states = setOf("s"),
            alphabet = setOf("a"),
            transitions = mapOf(TransitionKey("s", "a") to "s"),
            initial = "s",
            accepting = emptySet(),
            maxTraceEntries = 1,
        )
        bounded.process("a")
        expectThrown { bounded.process("a") }.toThrow<IllegalStateException>()
        expectThrown { (bounded.states as MutableSet).add("mutated") }.toThrow<UnsupportedOperationException>()
        expectThrown {
            (bounded.transitions as MutableMap)[TransitionKey("s", "b")] = "s"
        }.toThrow<UnsupportedOperationException>()

        val collisionNfa = subsetCollisionNfa(16, 16)
        expect(collisionNfa.toDfa().states.size).toBe(4)
        expectThrown { subsetCollisionNfa(2, 16).toDfa() }.toThrow<IllegalStateException>()
        val traceNfa = subsetCollisionNfa(16, 1)
        traceNfa.process("x")
        expectThrown { traceNfa.process("x") }.toThrow<IllegalStateException>()
        expectThrown {
            (containsAbNfa().currentStates as MutableSet).add("mutated")
        }.toThrow<UnsupportedOperationException>()
        val traceCellNfa = Nfa(
            states = setOf("a", "b"),
            alphabet = setOf("x"),
            transitions = mapOf(
                TransitionKey("a", "x") to setOf("a", "b"),
                TransitionKey("b", "x") to setOf("a", "b"),
            ),
            initial = "a",
            accepting = emptySet(),
            maxDfaStates = 16,
            maxTraceEntries = 16,
            maxTraceStateCells = 5,
        )
        traceCellNfa.process("x")
        expectThrown { traceCellNfa.process("x") }.toThrow<IllegalStateException>()

        val consume = PdaTransition("s", "x", "$", "s", listOf("$"))
        val sameConsume = PdaTransition("s", "x", "$", "s", listOf("$"))
        expect(sameConsume).toBe(consume)
        expect(sameConsume.hashCode()).toBe(consume.hashCode())
        expect("PdaTransition" in consume.toString()).toBeTrue()
        val grow = PdaTransition("s", null, "$", "s", listOf("$", "$"))
        val growing = PushdownAutomaton(
            states = setOf("s"),
            inputAlphabet = setOf("x"),
            stackAlphabet = setOf("$"),
            transitions = listOf(consume, grow),
            initial = "s",
            initialStackSymbol = "$",
            accepting = emptySet(),
            maxStackDepth = 4,
            maxTraceEntries = 16,
        )
        expectThrown { growing.processSequence(listOf("x")) }.toThrow<IllegalStateException>()

        val first = loopingDfa("first", "stay")
        val second = Dfa(
            states = setOf("fresh", "used"),
            alphabet = setOf("advance"),
            transitions = mapOf(
                TransitionKey("fresh", "advance") to "used",
                TransitionKey("used", "advance") to "used",
            ),
            initial = "fresh",
            accepting = emptySet(),
        )
        val modal = ModalStateMachine(
            modes = mapOf("ONE" to first, "TWO" to second),
            modeTransitions = mapOf(
                ModeTransitionKey("ONE", "next") to "TWO",
                ModeTransitionKey("TWO", "back") to "ONE",
            ),
            initialMode = "ONE",
        )
        modal.switchMode("next")
        modal.process("advance")
        modal.switchMode("back")
        modal.switchMode("next")
        expect(modal.activeMachine.currentState).toBe("fresh")
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
