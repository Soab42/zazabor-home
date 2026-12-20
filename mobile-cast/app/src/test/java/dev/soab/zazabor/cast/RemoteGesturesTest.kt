package dev.soab.zazabor.cast

import dev.soab.zazabor.cast.RemoteProto.Input
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RemoteGesturesTest {
    private val sent = mutableListOf<Input>()

    // A 1600x900 view showing a 1600x900 picture: touch pixels map 1:1 onto it.
    private fun engine(trackpad: Boolean = false): GestureEngine {
        val v = Viewport(1600f, 900f, 1600f, 900f)
        return GestureEngine(v, 1f, { sent += it }).also { it.trackpad = trackpad }
    }

    private fun one(x: Float, y: Float) = listOf(Pt(0, x, y))
    private fun two(x1: Float, y1: Float, x2: Float, y2: Float) = listOf(Pt(0, x1, y1), Pt(1, x2, y2))

    @Test
    fun aTapMovesToTheFingerAndClicks() {
        val e = engine()
        e.onTouch(0, one(800f, 450f))
        e.onTouch(90, emptyList())
        assertEquals(listOf(Input.MoveAbs(32768, 32768), Input.Button(1, true), Input.Button(1, false)), sent)
    }

    @Test
    fun aTrackpadTapClicksWhereThePointerIs() {
        val e = engine(trackpad = true)
        e.onTouch(0, one(10f, 10f))
        e.onTouch(80, emptyList())
        assertEquals(listOf(Input.Button(1, true), Input.Button(1, false)), sent)
    }

    @Test
    fun aSlowPressIsNotATap() {
        val e = engine()
        e.onTouch(0, one(100f, 100f))
        e.onTouch(600, emptyList())
        assertTrue(sent.isEmpty())
    }

    @Test
    fun dragInDirectModeFollowsTheFingerWithoutClicking() {
        val e = engine()
        e.onTouch(0, one(100f, 100f))
        e.onTouch(30, one(160f, 100f))
        e.onTouch(60, one(400f, 450f))
        e.onTouch(90, emptyList())
        assertEquals(Input.MoveAbs(6554, 7282), sent.first())
        assertTrue(sent.none { it is Input.Button })
        assertEquals(Input.MoveAbs(16384, 32768), sent.last())
    }

    @Test
    fun trackpadMovesAreRelativeAndSpeedUp() {
        val e = engine(trackpad = true)
        e.speed = 1f
        e.onTouch(0, one(500f, 500f))
        e.onTouch(20, one(520f, 500f))
        e.onTouch(40, one(525f, 500f))
        val moves = sent.filterIsInstance<Input.MoveRel>()
        assertEquals(2, moves.size)
        // 20 px moves the pointer by more than 20 (acceleration), 5 px by about 5.
        assertTrue(moves[0].dx > 20)
        assertTrue(moves[1].dx in 5..7)
        assertTrue(moves.all { it.dy == 0 })
    }

    @Test
    fun aTwoFingerTapIsARightClick() {
        val e = engine()
        e.onTouch(0, two(700f, 400f, 760f, 400f))
        e.onTouch(80, one(700f, 400f))
        e.onTouch(90, emptyList())
        assertEquals(listOf(Input.MoveAbs(29900, 29127), Input.Button(3, true), Input.Button(3, false)), sent.let { l -> listOf(l[0], l[1], l[2]) })
        assertEquals(3, sent.size)
    }

    @Test
    fun aThreeFingerTapIsAMiddleClick() {
        val e = engine(trackpad = true)
        e.onTouch(0, listOf(Pt(0, 100f, 100f), Pt(1, 200f, 100f), Pt(2, 300f, 100f)))
        e.onTouch(70, emptyList())
        assertEquals(listOf(Input.Button(2, true), Input.Button(2, false)), sent)
    }

    @Test
    fun longPressThenMoveDragsWithTheButtonHeld() {
        val e = engine()
        e.onTouch(0, one(400f, 300f))
        e.longPress(450)
        e.onTouch(500, one(500f, 300f))
        e.onTouch(600, emptyList())
        assertEquals(Input.Button(1, true), sent[1])
        assertEquals(Input.MoveAbs(16384, 21845), sent[0])
        assertEquals(Input.Button(1, false), sent.last())
        assertTrue(sent.any { it is Input.MoveAbs && it.x > 16384 })
    }

    @Test
    fun aLongPressTooEarlyDoesNothing() {
        val e = engine()
        e.onTouch(0, one(400f, 300f))
        e.longPress(100)
        assertTrue(sent.isEmpty())
    }

    @Test
    fun twoFingersMovingUpScrollThePageDown() {
        val e = engine()
        e.onTouch(0, two(700f, 500f, 760f, 500f))
        e.onTouch(30, two(700f, 460f, 760f, 460f))
        e.onTouch(60, two(700f, 380f, 760f, 380f))
        val wheel = sent.filterIsInstance<Input.Wheel>()
        assertTrue(wheel.isNotEmpty())
        // Fingers went up 120 px: more than three notches, content scrolls down (positive).
        assertTrue(wheel.sumOf { it.dy } > 24)
        assertTrue(wheel.all { it.dx == 0 })
    }

    @Test
    fun spreadingTwoFingersZoomsThePictureInsteadOfScrolling() {
        val v = Viewport(1600f, 900f, 1600f, 900f)
        val e = GestureEngine(v, 1f, { sent += it })
        e.onTouch(0, two(700f, 450f, 800f, 450f))
        e.onTouch(30, two(650f, 450f, 850f, 450f))
        assertTrue(v.zoom > 1.9f && v.zoom < 2.1f)
        assertTrue(sent.none { it is Input.Wheel })
    }

    @Test
    fun threeFingersPanTheZoomedPicture() {
        val v = Viewport(1600f, 900f, 1600f, 900f)
        v.zoomAt(2f, 0f, 0f)
        val e = GestureEngine(v, 1f, { sent += it })
        e.onTouch(0, listOf(Pt(0, 500f, 500f), Pt(1, 600f, 500f), Pt(2, 700f, 500f)))
        e.onTouch(30, listOf(Pt(0, 400f, 500f), Pt(1, 500f, 500f), Pt(2, 600f, 500f)))
        assertEquals(-100f, v.tx, 0.01f)
    }

    @Test
    fun viewportMapsTouchesOntoTheLetterboxedPicture() {
        // A 1920x1080 picture in a 2000x1000 view: 1777x1000 centred, 111 px bars at the sides.
        val v = Viewport(2000f, 1000f, 1920f, 1080f)
        val fit = v.fit()
        assertEquals(1777.8f, fit[2], 0.5f)
        assertEquals(111.1f, fit[0], 0.5f)
        assertEquals(0, v.toWire(0f, 0f)[0]) // in the bar: clamped to the edge
        assertEquals(65535, v.toWire(2000f, 1000f)[1])
        val mid = v.toWire(1000f, 500f)
        assertEquals(32768, mid[0])
        assertEquals(32768, mid[1])
    }

    @Test
    fun zoomKeepsTheFocalPointStillAndStaysInsideThePicture() {
        val v = Viewport(1600f, 900f, 1600f, 900f)
        val before = v.toWire(1200f, 300f)
        v.zoomAt(2f, 1200f, 300f)
        val after = v.toWire(1200f, 300f)
        assertEquals(before[0].toFloat(), after[0].toFloat(), 40f)
        assertEquals(before[1].toFloat(), after[1].toFloat(), 40f)
        v.pan(5000f, 5000f)
        assertEquals(0f, v.tx, 0.01f)
        v.pan(-9000f, -9000f)
        assertEquals(-1600f, v.tx, 0.01f)
        v.zoomAt(0.1f, 0f, 0f)
        assertEquals(1f, v.zoom, 0.001f)
        assertEquals(0f, v.tx, 0.001f)
    }

    @Test
    fun aZoomedLetterboxedPictureScrollsUpAndDownToTheViewsEdges() {
        // Two monitors side by side (3840x1080) on a landscape phone (2400x1080): 2400x675, 202.5 px
        // bars above and below. At 2x it is 1350 tall, so it must reach both the top and the bottom.
        val v = Viewport(2400f, 1080f, 3840f, 1080f)
        v.zoomAt(2f, 1200f, 540f)
        v.pan(0f, 9000f)
        assertEquals(0f, v.fit()[1] + v.ty, 0.5f) // its top at the view's top
        v.pan(0f, -9000f)
        assertEquals(1080f, v.fit()[1] + v.ty + v.fit()[3] * v.zoom, 0.5f) // its bottom at the view's bottom
    }

    @Test
    fun aFingerNearAnEdgeSlidesTheZoomedPicture() {
        val v = Viewport(1600f, 900f, 1600f, 900f)
        assertTrue(!v.edgePan(1590f, 450f, 20f)) // not zoomed: nothing to slide
        v.zoomAt(2f, 800f, 450f)
        val before = v.ty
        assertTrue(v.edgePan(800f, 895f, 20f)) // at the bottom edge: the picture moves up
        assertTrue(v.ty < before)
        assertTrue(!v.edgePan(800f, 450f, 20f)) // the middle: still
    }

    @Test
    fun speedSliderRange() {
        assertEquals(0.5f, speedOf(0), 0.001f)
        assertEquals(3f, speedOf(100), 0.001f)
        assertTrue(speedOf(50) in 1.5f..2.5f)
        assertTrue(accelerate(30f, 1f) > accelerate(3f, 1f) * 10)
    }

    @Test
    fun afterAPinchTheSameTwoFingersMoveThePicture() {
        val v = Viewport(1600f, 900f, 1600f, 900f)
        val e = GestureEngine(v, 1f, { sent += it })
        e.onTouch(0, two(700f, 450f, 900f, 450f))
        e.onTouch(16, two(500f, 450f, 1100f, 450f))
        assertTrue(v.zoom > 2f)
        val tx = v.tx
        // Fingers keep their distance and slide right: the picture follows, no wheel.
        e.onTouch(32, two(600f, 450f, 1200f, 450f))
        e.onTouch(48, two(700f, 450f, 1300f, 450f))
        assertTrue("moved ${v.tx - tx}", v.tx > tx + 150f)
        assertTrue(sent.none { it is Input.Wheel })
    }

    @Test
    fun aFingerRestingAtAnEdgeKeepsSlidingTheZoomedPicture() {
        val v = Viewport(1600f, 900f, 1600f, 900f)
        v.zoomAt(3f, 800f, 450f)
        val e = GestureEngine(v, 1f, { sent += it })
        e.onTouch(0, one(800f, 450f))
        e.onTouch(16, one(1590f, 450f))
        val tx = v.tx
        repeat(10) { e.edgeTick() }
        assertTrue("slid ${v.tx - tx}", v.tx < tx - 50f)
        assertTrue(sent.last() is Input.MoveAbs)
        // In the middle nothing slides.
        e.onTouch(32, one(800f, 450f))
        assertFalse(e.edgeTick())
    }

    @Test
    fun aTapThenASlideDragsWithTheLeftButton() {
        val e = engine(trackpad = true)
        e.onTouch(0, one(500f, 500f))
        e.onTouch(80, emptyList()) // the tap clicks
        e.onTouch(200, one(500f, 500f)) // down again, 120 ms later
        e.onTouch(230, one(540f, 500f)) // and slides
        e.onTouch(260, one(600f, 500f))
        e.onTouch(300, emptyList())
        val buttons = sent.filterIsInstance<Input.Button>()
        assertEquals(listOf(Input.Button(1, true), Input.Button(1, false), Input.Button(1, true), Input.Button(1, false)), buttons)
        // The second press comes before the moves, the release after them.
        val press = sent.lastIndexOf(Input.Button(1, true))
        assertTrue(sent.subList(press, sent.size - 1).drop(1).all { it is Input.MoveRel })
        assertTrue(sent.subList(press, sent.size).any { it is Input.MoveRel })
    }

    @Test
    fun aSlideLongAfterATapOnlyMoves() {
        val e = engine(trackpad = true)
        e.onTouch(0, one(500f, 500f))
        e.onTouch(80, emptyList())
        e.onTouch(600, one(500f, 500f))
        e.onTouch(630, one(560f, 500f))
        e.onTouch(660, emptyList())
        assertEquals(2, sent.count { it is Input.Button })
    }

    @Test
    fun twoQuickTapsDoubleClickAndTheHoldThenDragStillWorks() {
        val e = engine(trackpad = true)
        e.onTouch(0, one(500f, 500f))
        e.onTouch(80, emptyList())
        e.onTouch(150, one(500f, 500f))
        e.onTouch(220, emptyList())
        assertEquals(listOf(Input.Button(1, true), Input.Button(1, false), Input.Button(1, true), Input.Button(1, false)), sent)
        sent.clear()
        e.onTouch(2000, one(500f, 500f))
        e.longPress(2450)
        e.onTouch(2500, one(560f, 500f))
        e.onTouch(2600, emptyList())
        assertEquals(Input.Button(1, true), sent.first())
        assertEquals(Input.Button(1, false), sent.last())
    }

    @Test
    fun aDirectTapThenSlideDoesNotDrag() {
        val e = engine()
        e.onTouch(0, one(500f, 500f))
        e.onTouch(80, emptyList())
        e.onTouch(200, one(500f, 500f))
        e.onTouch(230, one(560f, 500f))
        e.onTouch(260, emptyList())
        assertEquals(2, sent.count { it is Input.Button })
    }

    @Test
    fun theEngineIsBusyWhileFingersZoomOrPoint() {
        val pad = engine(trackpad = true)
        assertFalse(pad.busy())
        pad.onTouch(0, one(500f, 500f))
        assertFalse(pad.busy()) // one finger moving the pointer: the picture may follow it
        pad.onTouch(10, two(500f, 500f, 600f, 500f))
        assertTrue(pad.busy())
        pad.onTouch(20, one(500f, 500f))
        assertTrue(pad.busy()) // what's left of a two-finger gesture
        pad.onTouch(30, emptyList())
        assertFalse(pad.busy())
        val direct = engine()
        direct.onTouch(0, one(500f, 500f))
        assertTrue(direct.busy())
    }

    @Test
    fun theWheelScrollsOneNotchPer22Units() {
        val w = WheelRoll(22f, 6f) { sent += it }
        w.down(0, 30f, 100f)
        assertEquals(0, w.move(30f, 104f)) // within the slop
        assertEquals(1, w.move(30f, 125f)) // 25 down: a notch down
        assertEquals(0, w.move(30f, 140f))
        assertEquals(1, w.move(30f, 150f))
        assertEquals(listOf(Input.Wheel(0, 8), Input.Wheel(0, 8)), sent)
        assertEquals(50f, w.roll, 0.01f) // the ridges rolled with the finger
        w.up(400)
        sent.clear()
        // Up, quickly: two notches up at once.
        w.down(1000, 30f, 100f)
        assertEquals(2, w.move(30f, 54f))
        assertEquals(listOf(Input.Wheel(0, -16)), sent)
        w.up(1100)
        assertTrue(sent.none { it is Input.Button })
    }

    @Test
    fun theWheelDraggedSidewaysScrollsLeftAndRightAndKeepsToIt() {
        val w = WheelRoll(22f, 6f) { sent += it }
        w.down(0, 30f, 100f)
        w.move(54f, 103f) // right: a notch to the right
        w.move(80f, 130f) // the finger drifts down too: still sideways only
        w.move(20f, 130f) // back left
        assertTrue(sent.all { it is Input.Wheel && it.dy == 0 })
        assertEquals(Input.Wheel(8, 0), sent.first())
        assertTrue(sent.any { (it as Input.Wheel).dx < 0 })
    }

    @Test
    fun aTapOnTheWheelIsAMiddleClick() {
        val w = WheelRoll(22f, 6f) { sent += it }
        w.down(0, 30f, 100f)
        w.move(32f, 102f)
        w.up(120)
        assertEquals(listOf(Input.Button(2, true), Input.Button(2, false)), sent)
        sent.clear()
        w.down(1000, 30f, 100f)
        w.up(1600) // held too long: nothing
        w.down(2000, 30f, 100f)
        w.up(2050, cancelled = true)
        assertTrue(sent.isEmpty())
    }

    @Test
    fun aZoomedPictureFollowsThePointerNearAnEdge() {
        val v = Viewport(1600f, 900f, 1600f, 900f)
        assertFalse(v.follow(65535, 65535, 50f)) // not zoomed: nothing to do
        v.zoomAt(2f, 800f, 450f) // shows the middle half: 400..1200 x 225..675 of the picture
        val p = v.fromWire(32768, 32768)
        assertEquals(800f, p[0], 1f)
        assertFalse(v.follow(32768, 32768, 50f)) // in the middle: still
        // Near the right edge: the picture moves left so the pointer is in the middle across,
        // and stays where it was up and down.
        val ty = v.ty
        val x = (1180f / 1600f * 65535).toInt()
        assertTrue(v.follow(x, 32768, 50f))
        assertEquals(800f, v.fromWire(x, 32768)[0], 1f)
        assertEquals(ty, v.ty, 0.01f)
        // At the picture's own corner it goes as far as it can, and no further.
        assertTrue(v.follow(65535, 65535, 50f))
        assertFalse(v.follow(65535, 65535, 50f))
        assertEquals(1600f, v.fromWire(65535, 65535)[0], 1f)
    }

    @Test
    fun theSideScrollerOnlyScrollsUpAndDownAndATapDoesNothing() {
        val side = WheelRoll(22f, 6f, upDownOnly = true, tapButton = null) { sent += it }
        side.down(0, 15f, 100f)
        assertEquals(0, side.move(60f, 104f)) // sideways: nothing
        assertEquals(1, side.move(60f, 126f)) // down: a notch down
        side.move(90f, 126f)
        side.up(500)
        assertEquals(listOf(Input.Wheel(0, 8)), sent)
        sent.clear()
        side.down(1000, 15f, 100f)
        side.up(1050)
        assertTrue(sent.isEmpty())
    }

    @Test
    fun twoFingersLandingUnevenlyStillScrollTheTrackpad() {
        // Real fingers: the second lands a moment later and the gap wobbles while they move.
        val e = GestureEngine(Viewport(1f, 1f, 1f, 1f), 1f, { sent += it }, zoomable = false).also { it.trackpad = true }
        e.onTouch(0, two(500f, 500f, 600f, 500f))
        e.onTouch(8, two(500f, 498f, 606f, 497f)) // the gap grew 6 px, the fingers barely moved
        var y = 497f
        for (k in 1..20) {
            y -= 8f
            e.onTouch(8L + k * 8, two(500f, y, 606f + (k % 3), y))
        }
        val wheel = sent.filterIsInstance<Input.Wheel>()
        assertTrue("scrolled ${wheel.sumOf { it.dy }}", wheel.sumOf { it.dy } >= 24)
    }

    @Test
    fun onThePictureAWobbleDoesNotZoomButASpreadDoes() {
        val v = Viewport(1600f, 900f, 1600f, 900f)
        val e = GestureEngine(v, 1f, { sent += it })
        e.onTouch(0, two(500f, 500f, 600f, 500f))
        e.onTouch(8, two(500f, 498f, 606f, 497f))
        for (k in 1..10) e.onTouch(8L + k * 8, two(500f, 497f - k * 8, 606f, 497f - k * 8))
        assertEquals(1f, v.zoom, 0.001f)
        assertTrue(sent.any { it is Input.Wheel })
    }

    @Test
    fun aQuickSwipeScrollsFurtherThanASlowOne() {
        fun notches(ms: Long): Int {
            val out = mutableListOf<Input>()
            val w = WheelRoll(22f, 6f, upDownOnly = true, tapButton = null) { out += it }
            w.down(0, 15f, 0f)
            // 220 px in 20 steps, over `ms` milliseconds.
            for (k in 1..20) w.move(15f, k * 11f, k * ms / 20)
            return out.filterIsInstance<Input.Wheel>().sumOf { it.dy } / 8
        }
        val slow = notches(1100) // 0.2 px/ms: about one notch per 22 px
        val fast = notches(100) // 2.2 px/ms
        assertEquals(10, slow)
        assertTrue("fast $fast slow $slow", fast >= slow * 3)
    }

    @Test
    fun aFlickOnTheSideScrollerKeepsScrollingAndSlowsDown() {
        val w = WheelRoll(22f, 6f, upDownOnly = true, tapButton = null, flings = true) { sent += it }
        w.down(0, 15f, 0f)
        for (k in 1..10) w.move(15f, k * 20f, k * 10L) // 2 px/ms
        w.up(100)
        val during = sent.size
        var frames = 0
        while (w.flinging && frames < 500) {
            w.flingStep(16f)
            frames++
        }
        assertTrue("fling sent ${sent.size - during}", sent.size > during)
        assertTrue(frames in 10..200)
        // A finger down stops it at once.
        w.down(5000, 15f, 0f)
        assertFalse(w.flinging)
    }

    @Test
    fun aSlideThatStopsBeforeLiftingDoesNotFling() {
        val w = WheelRoll(22f, 6f, upDownOnly = true, tapButton = null, flings = true) { sent += it }
        w.down(0, 15f, 0f)
        for (k in 1..10) w.move(15f, k * 20f, k * 10L)
        w.up(400) // held still for 300 ms first
        assertFalse(w.flinging)
    }
}
