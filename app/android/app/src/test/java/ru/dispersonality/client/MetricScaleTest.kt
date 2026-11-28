package ru.dispersonality.client

import org.junit.Assert.assertEquals
import org.junit.Test

class MetricScaleTest {
    @Test
    fun lengthUsesItsOwnCeiling() {
        assertEquals(0.1667f, metricFraction(0, 20.0), 0.0005f)
        assertEquals(0.9f, metricFraction(0, 108.0), 0.0005f)
    }

    @Test
    fun largeSpreadDoesNotTakeTheWholeScale() {
        assertEquals(0.8433f, metricFraction(1, 3_373.0), 0.0005f)
        assertEquals(0.25f, metricFraction(1, 1_000.0), 0.0005f)
    }

    @Test
    fun ratesStayBetweenZeroAndOne() {
        assertEquals(0.08f, metricFraction(3, 0.08), 0.0005f)
        assertEquals(0.82f, metricFraction(4, 0.82), 0.0005f)
        assertEquals(0.41f, metricFraction(2, 24.59), 0.0005f)
        assertEquals(0.4f, metricFraction(5, 6.0), 0.0005f)
    }

    @Test
    fun overflowIsClampedToFullBar() {
        assertEquals(1.0f, metricFraction(2, 600.0), 0.0005f)
        assertEquals(1.0f, metricFraction(1, 99_999.0), 0.0005f)
    }

    @Test
    fun missingDataAndUnknownComponentFallBack() {
        assertEquals(0.0f, metricFraction(0, 0.0), 0.0005f)
        assertEquals(0.0f, metricFraction(7, 5.0), 0.0005f)
        assertEquals(0.5f, metricFraction(7, 5.0, fallbackMax = 10.0), 0.0005f)
    }
}
