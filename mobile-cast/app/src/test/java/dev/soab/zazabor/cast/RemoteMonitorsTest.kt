package dev.soab.zazabor.cast

import org.json.JSONArray
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class RemoteMonitorsTest {
    private val sideBySide = listOf(
        Monitor("eDP-1", 0, 0, 1920, 1080, true),
        Monitor("HDMI-1", 1920, 0, 1920, 1080, false),
    )

    @Test
    fun thePcsListReadsWithPositions() {
        val arr = JSONArray("""[{"name":"eDP-1","x":0,"y":0,"w":1920,"h":1080,"primary":true},{"name":"HDMI-1","x":1920,"y":-200,"w":2560,"h":1440,"primary":false}]""")
        val list = Monitor.list(arr)
        assertEquals(Monitor("HDMI-1", 1920, -200, 2560, 1440, false), list[1])
        assertTrue(list[0].primary)
    }

    @Test
    fun aListWithoutPositionsGoesInARow() {
        val list = Monitor.list(JSONArray("""["one","two"]"""))
        assertEquals(2, list.size)
        assertTrue(list[1].x > list[0].x)
        assertEquals("two", list[1].name)
    }

    @Test
    fun theMapKeepsTheDesksArrangement() {
        val boxes = layoutMonitors(sideBySide, 200f, 50f, 2f)
        // Two 16:9 screens side by side fill a 32:9 strip: 177.8 × 50, centred.
        assertTrue(boxes[0].r < boxes[1].l)
        assertEquals(boxes[0].t, boxes[1].t, 0.01f)
        assertEquals(200f / 2, (boxes[0].l + boxes[1].r) / 2, 0.01f)
        assertEquals(49f, boxes[0].b, 0.01f)
    }

    @Test
    fun oneAboveTheOtherStacks() {
        val stacked = listOf(Monitor("a", 0, 0, 1920, 1080, true), Monitor("b", 0, 1080, 1920, 1080, false))
        val boxes = layoutMonitors(stacked, 100f, 100f, 0f)
        assertEquals(boxes[0].b, boxes[1].t, 0.01f)
    }

    @Test
    fun aTapPicksTheMonitorUnderOrNearTheFinger() {
        val boxes = layoutMonitors(sideBySide, 200f, 50f, 4f)
        assertEquals(0, monitorAt(boxes, boxes[0].cx, boxes[0].cy, 10f))
        assertEquals(1, monitorAt(boxes, boxes[1].cx, boxes[1].cy, 10f))
        // In the gap between them: the nearer one.
        assertEquals(1, monitorAt(boxes, boxes[1].l - 0.5f, 25f, 10f))
        // Far off: none.
        assertNull(monitorAt(boxes, 500f, 25f, 10f))
    }

    @Test
    fun theMapIsAsWideAsTheDeskWithinLimits() {
        assertEquals(128f, monitorMapWidth(sideBySide, 36f), 0.01f)
        assertEquals(36f, monitorMapWidth(listOf(Monitor("tall", 0, 0, 1080, 1920, true)), 36f), 0.01f)
        val five = (0 until 5).map { Monitor("$it", it * 1920, 0, 1920, 1080, it == 0) }
        assertEquals(144f, monitorMapWidth(five, 36f), 0.01f)
    }
}
