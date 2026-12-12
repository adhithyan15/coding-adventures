package com.codingadventures.featurenormalization

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.math.abs
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = FeatureNormalizationTest()

    add(suite, "standardScalerCentersAndScalesColumns", t::standardScalerCentersAndScalesColumns)
    add(suite, "minMaxScalerMapsColumnsToUnitRange", t::minMaxScalerMapsColumnsToUnitRange)
    add(suite, "constantColumnsMapToZero", t::constantColumnsMapToZero)

    exitProcess(L0Runner.runMain(suite, args))
}

private fun add(suite: Suite, id: String, body: () -> Unit) {
    suite.add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

private fun expectClose(actual: Double, expected: Double, eps: Double) {
    expect(actual.isFinite()).toBeTrue()
    expect(abs(actual - expected)).toBeLessThanOrEqual(eps)
}

class FeatureNormalizationTest {
    private val rows = listOf(
        listOf(1000.0, 3.0, 1.0),
        listOf(1500.0, 4.0, 0.0),
        listOf(2000.0, 5.0, 1.0),
    )

    fun standardScalerCentersAndScalesColumns() {
        val scaler = FeatureNormalization.fitStandardScaler(rows)
        expectClose(scaler.means[0], 1500.0, 1.0e-9)
        expectClose(scaler.means[1], 4.0, 1.0e-9)

        val transformed = FeatureNormalization.transformStandard(rows, scaler)
        expectClose(transformed[0][0], -1.224744871391589, 1.0e-9)
        expectClose(transformed[1][0], 0.0, 1.0e-9)
        expectClose(transformed[2][0], 1.224744871391589, 1.0e-9)
    }

    fun minMaxScalerMapsColumnsToUnitRange() {
        val transformed = FeatureNormalization.transformMinMax(rows, FeatureNormalization.fitMinMaxScaler(rows))

        expect(transformed[0]).toBe(listOf(0.0, 0.0, 1.0))
        expect(transformed[1]).toBe(listOf(0.5, 0.5, 0.0))
        expect(transformed[2]).toBe(listOf(1.0, 1.0, 1.0))
    }

    fun constantColumnsMapToZero() {
        val data = listOf(listOf(1.0, 7.0), listOf(2.0, 7.0))

        val standard = FeatureNormalization.transformStandard(data, FeatureNormalization.fitStandardScaler(data))
        val minMax = FeatureNormalization.transformMinMax(data, FeatureNormalization.fitMinMaxScaler(data))

        expectClose(standard[0][1], 0.0, 1.0e-9)
        expectClose(minMax[0][1], 0.0, 1.0e-9)
    }
}
