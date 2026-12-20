package dev.soab.zazabor.cast

import dev.soab.zazabor.cast.RemoteProto.Input
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sign
import kotlin.math.sqrt

/** One finger on the screen. */
data class Pt(val id: Int, val x: Float, val y: Float)

/**
 * Where the PC's picture sits inside the view and how it's zoomed. The picture is laid out to fit
 * (letterboxed) and then scaled by `zoom` about its own top-left corner and moved by
 * (`tx`, `ty`), which is what the view's scale and translation do on the SurfaceView.
 */
class Viewport(var viewW: Float, var viewH: Float, var picW: Float, var picH: Float) {
    var zoom = 1f
    var tx = 0f
    var ty = 0f

    /** The fitted picture's rectangle before zoom: left, top, width, height. */
    fun fit(): FloatArray {
        if (picW <= 0f || picH <= 0f || viewW <= 0f || viewH <= 0f) return floatArrayOf(0f, 0f, viewW, viewH)
        val s = min(viewW / picW, viewH / picH)
        val w = picW * s
        val h = picH * s
        return floatArrayOf((viewW - w) / 2, (viewH - h) / 2, w, h)
    }

    /** A touch position as 0..65535 across the PC's monitor (clamped to the picture). */
    fun toWire(px: Float, py: Float): IntArray {
        val (fx, fy, fw, fh) = fit().let { listOf(it[0], it[1], it[2], it[3]) }
        val u = ((px - fx - tx) / (fw * zoom)).coerceIn(0f, 1f)
        val v = ((py - fy - ty) / (fh * zoom)).coerceIn(0f, 1f)
        return intArrayOf((u * 65535f + 0.5f).toInt(), (v * 65535f + 0.5f).toInt())
    }

    /** Zooms by `factor` keeping the point under (`cx`, `cy`) where it is. */
    fun zoomAt(factor: Float, cx: Float, cy: Float) {
        val (fx, fy) = fit().let { it[0] to it[1] }
        val next = (zoom * factor).coerceIn(1f, MAX_ZOOM)
        val f = next / zoom
        tx = cx - fx - (cx - fx - tx) * f
        ty = cy - fy - (cy - fy - ty) * f
        zoom = next
        clamp()
    }

    fun pan(dx: Float, dy: Float) {
        tx += dx
        ty += dy
        clamp()
    }

    fun reset() {
        zoom = 1f
        tx = 0f
        ty = 0f
    }

    /** Where a 0..65535 position on the PC's monitor is in the view, as it's zoomed now. */
    fun fromWire(x: Int, y: Int): FloatArray {
        val f = fit()
        return floatArrayOf(f[0] + tx + x / 65535f * f[2] * zoom, f[1] + ty + y / 65535f * f[3] * zoom)
    }

    /**
     * Zoomed in, keeps the PC's pointer in sight: when it comes within `margin` of an edge of the
     * view (or past it), the picture moves so the pointer is in the middle again on that axis
     * (only that one, so following a line of text doesn't jolt the picture up and down). True if
     * the picture moved.
     */
    fun follow(x: Int, y: Int, margin: Float): Boolean {
        if (zoom <= 1.01f || viewW <= 0f || viewH <= 0f) return false
        val (px, py) = fromWire(x, y).let { it[0] to it[1] }
        val (ox, oy) = tx to ty
        if (px < margin || px > viewW - margin) tx += viewW / 2f - px
        if (py < margin || py > viewH - margin) ty += viewH / 2f - py
        if (tx == ox && ty == oy) return false
        clamp()
        return tx != ox || ty != oy
    }

    /**
     * While zoomed, a finger near an edge of the view slides the picture that way, so what's off
     * screen can be reached with the finger that also moves the pointer. Deeper into the edge band
     * means faster. True if the picture moved.
     */
    fun edgePan(x: Float, y: Float, step: Float): Boolean {
        if (zoom <= 1.01f || viewW <= 0f || viewH <= 0f) return false
        fun push(p: Float, size: Float): Float {
            val band = size * EDGE
            return when {
                p < band -> step * (1f - p / band)
                p > size - band -> -step * (1f - (size - p) / band)
                else -> 0f
            }
        }
        val dx = push(x, viewW)
        val dy = push(y, viewH)
        if (dx == 0f && dy == 0f) return false
        val (ox, oy) = tx to ty
        pan(dx, dy)
        return tx != ox || ty != oy
    }

    /**
     * Keeps the zoomed picture in view: larger than the view on an axis, it moves until its edges
     * meet the view's edges (not just the fitted rectangle's, which left a letterboxed picture
     * unable to scroll up or down); smaller, it stays centred.
     */
    private fun clamp() {
        val f = fit()
        tx = clampAxis(tx, f[0], f[2] * zoom, viewW)
        ty = clampAxis(ty, f[1], f[3] * zoom, viewH)
    }

    private fun clampAxis(t: Float, start: Float, size: Float, view: Float): Float =
        if (size <= view) (view - size) / 2f - start else t.coerceIn(view - size - start, -start)

    companion object {
        const val MAX_ZOOM = 5f
        /** The share of the view at each edge where a finger slides a zoomed picture. */
        const val EDGE = 0.12f
    }
}

/**
 * How much further a scroll goes at this finger speed (dp per millisecond): slow slides keep one
 * notch per step, a quick swipe goes up to four times as far.
 */
fun scrollGain(dpPerMs: Float): Float = 1f + ((dpPerMs - 0.25f) * 1.5f).coerceIn(0f, 3f)

/** A finger's speed along a scroll, smoothed over the last few touch events. */
class ScrollSpeed(private val pxPerDp: Float) {
    private var lastT = -1L
    /** dp per millisecond. */
    var dpPerMs = 0f
        private set

    fun reset() {
        lastT = -1L
        dpPerMs = 0f
    }

    /** The finger moved `px` since the last event, at time `t`; the gain for this step. */
    fun step(px: Float, t: Long): Float {
        if (lastT >= 0) {
            val now = abs(px) / pxPerDp / max(1L, t - lastT).toFloat()
            dpPerMs = if (dpPerMs == 0f) now else dpPerMs * 0.6f + now * 0.4f
        }
        lastT = t
        return scrollGain(dpPerMs)
    }

    /** Milliseconds since the last step. */
    fun idleFor(t: Long): Long = if (lastT < 0) Long.MAX_VALUE else t - lastT
}

/** The pointer's speed: slow movements stay precise, quick ones cover the screen. */
fun accelerate(delta: Float, speed: Float): Float {
    val a = abs(delta)
    val gain = speed * (1f + min(a, 40f) / 20f)
    return delta * gain
}

/**
 * The scroll wheel between the Left and Right buttons: dragged down it scrolls down (like a mouse
 * wheel rolled towards you), sideways it scrolls left or right, about one notch per `notchPx` of
 * travel. A drag keeps to the axis it starts along, so a long roll down doesn't drift sideways. A
 * tap is a middle click. Each notch goes out whole (eight eighths, the wire's unit), so the tick
 * the phone gives under the finger is a click on the PC. The side scroller along the trackpad is the
 * same with `upDownOnly` and no tap button.
 */
class WheelRoll(
    private val notchPx: Float,
    private val slop: Float,
    private val upDownOnly: Boolean = false,
    private val tapButton: Int? = 2,
    /** A quick slide that's still moving when the finger lifts keeps scrolling, slowing down. */
    private val flings: Boolean = false,
    private val pxPerDp: Float = 1f,
    private val send: (Input) -> Unit,
) {
    private val speed = ScrollSpeed(pxPerDp)
    /** The fling's speed along the axis, px per millisecond (0: none). */
    private var flingV = 0f
    val flinging: Boolean get() = flingV != 0f

    /** How far the ridges have rolled, for drawing them. */
    var roll = 0f
        private set
    private var downAt = 0L
    private var startX = 0f
    private var startY = 0f
    private var lastX = 0f
    private var lastY = 0f
    private var sideways: Boolean? = null
    private var rem = 0f
    private var active = false

    fun down(t: Long, x: Float, y: Float) {
        downAt = t
        startX = x
        startY = y
        lastX = x
        lastY = y
        sideways = null
        rem = 0f
        active = true
        flingV = 0f
        speed.reset()
        speed.step(0f, t)
    }

    /**
     * The finger moved; the notches this sent (for a tick under the finger). With the event's time
     * `t`, quicker slides scroll further ([scrollGain]).
     */
    fun move(x: Float, y: Float, t: Long? = null): Int {
        if (!active) return 0
        val dx = x - lastX
        val dy = y - lastY
        lastX = x
        lastY = y
        if (sideways == null) {
            val ax = abs(x - startX)
            val ay = abs(y - startY)
            if (max(ax, ay) <= slop) return 0
            if (upDownOnly && ay <= slop) return 0
            sideways = !upDownOnly && ax > ay
            // What it took to decide counts too, so the first notch isn't late.
            val along = if (sideways == true) x - startX else y - startY
            rem = along * (if (t != null) speed.step(along, t) else 1f)
            if (sideways == false) roll += y - startY
        } else {
            val along = if (sideways == true) dx else dy
            rem += along * (if (t != null) speed.step(along, t) else 1f)
            if (sideways == false) roll += dy
        }
        return emit()
    }

    /** Sends the whole notches `rem` holds. */
    private fun emit(): Int {
        val notches = (rem / notchPx).toInt()
        if (notches == 0) return 0
        rem -= notches * notchPx
        val eighths = notches * 8
        send(if (sideways == true) Input.Wheel(eighths, 0) else Input.Wheel(0, eighths))
        return abs(notches)
    }

    /** One frame of a fling, `ms` long: the notches it sent. Call while [flinging]. */
    fun flingStep(ms: Float): Int {
        if (flingV == 0f) return 0
        rem += flingV * ms
        roll += flingV * ms
        flingV *= FLING_DECAY.pow(ms / 16f)
        if (abs(flingV) < FLING_STOP * pxPerDp) flingV = 0f
        return emit()
    }

    /** The finger lifted: a short touch that didn't roll is a middle click. */
    fun up(t: Long, cancelled: Boolean = false) {
        if (!active) return
        active = false
        // Still moving quickly when it lifted (not held still first): it keeps going.
        if (flings && !cancelled && sideways == false && speed.idleFor(t) < 50 && speed.dpPerMs > FLING_MIN) {
            flingV = speed.dpPerMs * pxPerDp * sign(lastY - startY)
        }
        val button = tapButton
        if (button != null && !cancelled && sideways == null && t - downAt < TAP_MS) {
            send(Input.Button(button, true))
            send(Input.Button(button, false))
        }
    }

    companion object {
        const val TAP_MS = 300L
        /** dp per ms: slower than this at lift, no fling; it ends below [FLING_STOP]. */
        const val FLING_MIN = 0.8f
        const val FLING_STOP = 0.1f
        /** What's left of the fling's speed after each 16 ms. */
        const val FLING_DECAY = 0.94f
    }
}

/**
 * Turns fingers into the PC's mouse. Feed it the fingers that are down after each touch event
 * (empty when all are up). Direct mode puts the pointer where a finger is; trackpad mode moves it
 * by how far the finger moved. Both: a tap clicks, a two-finger tap right-clicks, a three-finger
 * tap middle-clicks, a long press then a move drags, two fingers moving scroll or (spreading or
 * pinching) zoom the picture, and once they've zoomed, the same two fingers move it; three fingers
 * moving pan it too. A finger resting near an edge of a zoomed picture keeps sliding it that way.
 * Trackpad mode also drags with a tap, then a slide: a finger that comes down within [tapMs] of a
 * tap and moves holds the left button until it lifts (a second tap without moving double-clicks).
 */
class GestureEngine(
    private val viewport: Viewport,
    private val density: Float,
    private val send: (Input) -> Unit,
    /** Two fingers may zoom (the picture); a bare trackpad only scrolls. */
    private val zoomable: Boolean = true,
    private val onViewport: () -> Unit = {},
) {
    var trackpad = false
    var speed = 1.4f

    private val slop = 10f * density
    private val tapMs = 280L
    private val longMs = 420L
    /** Pixels of two-finger travel for one wheel notch. */
    private val notchPx = 30f * density
    /** How far two fingers must spread or pinch (more than they move) to zoom. */
    private val pinchSlop = 24f * density
    /** What two fingers are doing, decided once they've moved enough: scrolling or zooming. */
    private var twoScroll: Boolean? = null
    private val scrollSpeed = ScrollSpeed(density)

    private var count = 0
    private var downAt = 0L
    private var start: List<Pt> = emptyList()
    /** Where the fingers were when the most came down: a multi-finger tap clicks there. */
    private var peakPts: List<Pt> = emptyList()
    private var last: List<Pt> = emptyList()
    private var moved = false
    private var dragging = false
    private var pinched = false
    private var peak = 0
    private var wheelRemX = 0f
    private var wheelRemY = 0f
    private var longPending = false
    /** When the last one-finger trackpad tap clicked, and whether this touch came soon after one. */
    private var lastTapAt = Long.MIN_VALUE / 2
    private var afterTap = false

    /** True while a long press is waiting for the caller to call [longPress]. */
    fun wantsLongPress(): Boolean = longPending

    /**
     * The fingers are zooming or moving the picture, or (direct mode) pointing at it: the picture
     * mustn't move under them on its own.
     */
    fun busy(): Boolean = count >= 2 || (count > 0 && (pinched || peak > 1 || !trackpad))

    fun onTouch(t: Long, pts: List<Pt>) {
        val n = pts.size
        if (n != count) transition(t, pts)
        else if (n > 0) move(t, pts)
        count = n
        last = pts
    }

    private fun centroid(p: List<Pt>) = floatArrayOf(p.map { it.x }.average().toFloat(), p.map { it.y }.average().toFloat())

    private fun spread(p: List<Pt>): Float = if (p.size < 2) 0f else hypot(p[0].x - p[1].x, p[0].y - p[1].y)

    private fun transition(t: Long, pts: List<Pt>) {
        val n = pts.size
        if (n > count) {
            // A finger came down.
            if (dragging) endDrag()
            if (count == 0) {
                downAt = t
                moved = false
                pinched = false
                peak = 0
                wheelRemX = 0f
                wheelRemY = 0f
                afterTap = trackpad && n == 1 && t - lastTapAt < tapMs
            }
            peak = max(peak, n)
            start = pts
            peakPts = pts
            longPending = n == 1
            twoScroll = null
            scrollSpeed.reset()
        } else {
            // A finger lifted.
            longPending = false
            if (dragging) {
                endDrag()
            } else if (n == 0 && !moved && !pinched && t - downAt < tapMs) {
                click(peak, peakPts)
                lastTapAt = if (peak == 1) t else Long.MIN_VALUE / 2
            }
            start = pts
        }
    }

    private fun click(fingers: Int, at: List<Pt>) {
        val button = when (fingers) {
            1 -> 1
            2 -> 3
            else -> 2
        }
        if (!trackpad) {
            val c = centroid(at)
            val w = viewport.toWire(c[0], c[1])
            send(Input.MoveAbs(w[0], w[1]))
        }
        send(Input.Button(button, true))
        send(Input.Button(button, false))
    }

    /** The caller's long-press timer fired with the same single finger still down. */
    fun longPress(t: Long) {
        if (count != 1 || moved || !longPending || t - downAt < longMs) return
        longPending = false
        dragging = true
        if (!trackpad) {
            val w = viewport.toWire(last[0].x, last[0].y)
            send(Input.MoveAbs(w[0], w[1]))
        }
        send(Input.Button(1, true))
    }

    /**
     * Called about 60 times a second while one finger is down: a finger resting in an edge band of
     * a zoomed picture keeps sliding it (and the pointer under the finger follows). True if it moved.
     */
    fun edgeTick(): Boolean {
        if (trackpad || count != 1 || peak > 1 || (!moved && !dragging) || last.isEmpty()) return false
        val p = last[0]
        if (!viewport.edgePan(p.x, p.y, 10f * density)) return false
        val w = viewport.toWire(p.x, p.y)
        send(Input.MoveAbs(w[0], w[1]))
        onViewport()
        return true
    }

    private fun endDrag() {
        dragging = false
        send(Input.Button(1, false))
    }

    private fun move(t: Long, pts: List<Pt>) {
        val n = pts.size
        val c = centroid(pts)
        val prev = centroid(last)
        val dx = c[0] - prev[0]
        val dy = c[1] - prev[1]
        if (!moved && hypot(c[0] - centroid(start)[0], c[1] - centroid(start)[1]) > slop) moved = true
        when (n) {
            1 -> {
                // The finger left over after a two-finger gesture does nothing until it lifts.
                if ((!moved && !dragging) || peak > 1) return
                longPending = false
                if (afterTap && !dragging) {
                    // Tap, then slide: the button goes down where the pointer is, then it moves.
                    afterTap = false
                    lastTapAt = Long.MIN_VALUE / 2
                    dragging = true
                    send(Input.Button(1, true))
                }
                if (trackpad) {
                    val rx = accelerate(dx, speed).toInt()
                    val ry = accelerate(dy, speed).toInt()
                    if (rx != 0 || ry != 0) send(Input.MoveRel(rx, ry))
                } else {
                    if (viewport.edgePan(pts[0].x, pts[0].y, 22f * density)) onViewport()
                    val w = viewport.toWire(pts[0].x, pts[0].y)
                    send(Input.MoveAbs(w[0], w[1]))
                }
            }
            2 -> {
                val before = spread(last)
                val now = spread(pts)
                if (twoScroll == null && start.size == 2) {
                    // Decided once, from where the fingers came down, so a wobble in the gap
                    // between them doesn't turn a scroll into a zoom halfway.
                    val stretch = abs(now - spread(start))
                    val travel = hypot(c[0] - centroid(start)[0], c[1] - centroid(start)[1])
                    twoScroll = when {
                        zoomable && stretch > pinchSlop && stretch > travel -> false
                        travel > slop -> true
                        else -> null
                    }
                    if (twoScroll == false) pinched = true
                }
                if (twoScroll == false) {
                    // Spreading or pinching zooms, and the same two fingers move the picture.
                    if (before > 0f) viewport.zoomAt(now / before, c[0], c[1])
                    viewport.pan(dx, dy)
                    onViewport()
                } else if (twoScroll == true) {
                    // Quicker fingers scroll further.
                    val gain = scrollSpeed.step(hypot(dx, dy), t)
                    wheelRemX += dx * gain
                    wheelRemY += dy * gain
                    val ex = (wheelRemX / notchPx * 8f).toInt()
                    val ey = (wheelRemY / notchPx * 8f).toInt()
                    if (ex != 0 || ey != 0) {
                        wheelRemX -= ex * notchPx / 8f
                        wheelRemY -= ey * notchPx / 8f
                        // Fingers moving up scroll the page down, like the phone's own lists.
                        send(Input.Wheel(-ex, -ey))
                    }
                }
            }
            else -> {
                if (moved) {
                    viewport.pan(dx, dy)
                    onViewport()
                }
            }
        }
    }
}

/** How far the speed slider (0..100) turns the pointer: 0.5x to 3x. */
fun speedOf(progress: Int): Float = 0.5f + 2.5f * sqrt(progress.coerceIn(0, 100) / 100f)
