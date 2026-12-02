package com.codingadventures.logicgates

import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.expect
import java.lang.reflect.Constructor
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Method
import java.lang.reflect.Modifier

/**
 * The module is built with -Xno-param-assertions, so every public member with
 * a reference-typed parameter must guard null itself. This test enumerates
 * them by reflection and proves each one rejects null with a package-chosen
 * IllegalArgumentException (never a silent success or a raw NPE).
 */
class NullGuardTest {
    private fun defaultFor(t: Class<*>): Any? = when (t) {
        Int::class.javaPrimitiveType -> 1
        String::class.java -> "x"
        IntArray::class.java -> intArrayOf(1, 1)
        else -> error("unsupported param type $t")
    }

    private fun cause(block: () -> Unit): Throwable? =
        try { block(); null } catch (e: InvocationTargetException) { e.cause }

    private fun check(types: Array<Class<*>>, what: String, call: (Array<Any?>) -> Unit) {
        for (i in types.indices) {
            if (types[i].isPrimitive) continue
            val args = Array(types.size) { defaultFor(types[it]) }
            args[i] = null
            val c = cause { call(args) }
            expect(c is IllegalArgumentException).toBeTrue()
            expect(c is NullPointerException).toBeFalse()
        }
    }

    fun register(suite: Suite) {
        addTest(suite, "nullGuard/everyPublicReferenceParameterIsGuarded", ::everyPublicReferenceParameterIsGuarded)
        addTest(suite, "nullGuard/constructorsStillWorkWithValidArguments", ::constructorsStillWorkWithValidArguments)
    }

    fun everyPublicReferenceParameterIsGuarded() {
        var checked = 0
        val gateMethods: List<Method> = LogicGates::class.java.declaredMethods.filter {
            Modifier.isPublic(it.modifiers) && !it.isSynthetic && it.parameterTypes.any { t -> !t.isPrimitive }
        }
        for (m in gateMethods) {
            check(m.parameterTypes, m.name) { m.invoke(LogicGates, *it) }
            checked++
        }
        expect(gateMethods.map { it.name }.containsAll(listOf("AND_N", "OR_N", "XOR_N"))).toBeTrue()
        for (k in listOf(InvalidBitException::class.java, InvalidShapeException::class.java)) {
            for (ctor: Constructor<*> in k.constructors) {
                if (ctor.parameterTypes.none { !it.isPrimitive }) continue
                check(ctor.parameterTypes, k.simpleName) { ctor.newInstance(*it) }
                checked++
            }
        }
        expect(checked).toBe(5)
    }

    fun constructorsStillWorkWithValidArguments() {
        expect(InvalidBitException("p", 3).parameter).toBe("p")
        expect(InvalidShapeException("p", "m").parameter).toBe("p")
    }
}
