package dev.soab.zazabor.cast

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.view.MotionEvent
import android.view.View
import org.json.JSONArray
import kotlin.math.max
import kotlin.math.min

/** One of the PC's monitors and where it sits on the desk, in X's pixels (the PC's `monitors`). */
data class Monitor(val name: String, val x: Int, val y: Int, val w: Int, val h: Int, val primary: Boolean) {
    companion object {
        /** The PC's list; a PC that sends no positions gets its monitors in a row. */
        fun list(arr: JSONArray?): List<Monitor> {
            if (arr == null) return emptyList()
            return (0 until arr.length()).map { i ->
                val o = arr.optJSONObject(i)
                if (o == null || !o.has("w")) {
                    Monitor(arr.optString(i, ""), i * 16, 0, 16, 9, i == 0)
                } else {
                    Monitor(o.optString("name"), o.optInt("x"), o.optInt("y"), max(1, o.optInt("w")), max(1, o.optInt("h")), o.optBoolean("primary"))
                }
            }
        }
    }
}

/** A monitor's box in the map, in view pixels. */
data class Box(val l: Float, val t: Float, val r: Float, val b: Float) {
    val cx: Float get() = (l + r) / 2
    val cy: Float get() = (t + b) / 2
}

/**
 * The monitors laid out in a `w`×`h` area as they sit on the desk: scaled to fit, centred, with
 * `gap` between neighbours.
 */
fun layoutMonitors(list: List<Monitor>, w: Float, h: Float, gap: Float): List<Box> {
    if (list.isEmpty()) return emptyList()
    val minX = list.minOf { it.x }
    val minY = list.minOf { it.y }
    val spanW = (list.maxOf { it.x + it.w } - minX).toFloat()
    val spanH = (list.maxOf { it.y + it.h } - minY).toFloat()
    val s = min(w / spanW, h / spanH)
    val ox = (w - spanW * s) / 2
    val oy = (h - spanH * s) / 2
    val inset = gap / 2
    return list.map { m ->
        Box(ox + (m.x - minX) * s + inset, oy + (m.y - minY) * s + inset, ox + (m.x - minX + m.w) * s - inset, oy + (m.y - minY + m.h) * s - inset)
    }
}

/** The monitor under a finger at (x, y): the box it's in, else the nearest within `slop`. */
fun monitorAt(boxes: List<Box>, x: Float, y: Float, slop: Float): Int? {
    var best: Int? = null
    var bestD = Float.MAX_VALUE
    boxes.forEachIndexed { i, b ->
        val dx = max(0f, max(b.l - x, x - b.r))
        val dy = max(0f, max(b.t - y, y - b.b))
        val d = dx * dx + dy * dy
        if (d < bestD) {
            bestD = d
            best = i
        }
    }
    return if (bestD <= slop * slop) best else null
}

/** The map's width for its height: the desk's shape, kept between a square and four times as wide. */
fun monitorMapWidth(list: List<Monitor>, height: Float): Float {
    if (list.isEmpty()) return height
    val spanW = (list.maxOf { it.x + it.w } - list.minOf { it.x }).toFloat()
    val spanH = (list.maxOf { it.y + it.h } - list.minOf { it.y }).toFloat()
    return (height * spanW / spanH).coerceIn(height, height * 4)
}

/**
 * The screen switcher: the PC's monitors drawn small, the way they sit on the desk, each numbered;
 * the one on show is lit. A tap on one shows it, so there's no cycling through them to get there.
 */
class MonitorMap(context: Context, private val onPick: (Int) -> Unit) : View(context) {
    private val density = resources.displayMetrics.density
    var monitors: List<Monitor> = emptyList()
        set(value) {
            if (field == value) return
            field = value
            requestLayout()
            invalidate()
            describe()
        }
    var current = 0
        set(value) {
            if (field == value) return
            field = value
            invalidate()
            describe()
        }
    private var boxes: List<Box> = emptyList()
    private val r = RectF()
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = context.getColor(R.color.surface_high) }
    private val litFill = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = context.getColor(R.color.accent_soft) }
    private val edge = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = density
        color = context.getColor(R.color.outline)
    }
    private val litEdge = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 2 * density
        color = context.getColor(R.color.accent)
    }
    private val label = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textAlign = Paint.Align.CENTER
        textSize = 13 * density
        isFakeBoldText = true
    }
    private val text = context.getColor(R.color.text)
    private val accent = context.getColor(R.color.accent)

    init {
        isClickable = true
        describe()
    }

    private fun describe() {
        val m = monitors.getOrNull(current)
        contentDescription = "Screens: tap one to show it. Showing screen ${current + 1} of ${monitors.size}" + (m?.name?.takeIf { it.isNotEmpty() }?.let { ", $it" } ?: "")
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val h = (36 * density).toInt()
        setMeasuredDimension(monitorMapWidth(monitors, h.toFloat()).toInt() + (8 * density).toInt(), h)
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        boxes = layoutMonitors(monitors, w.toFloat(), h.toFloat(), 3 * density)
    }

    override fun onDraw(canvas: Canvas) {
        if (boxes.size != monitors.size) boxes = layoutMonitors(monitors, width.toFloat(), height.toFloat(), 3 * density)
        val corner = 4 * density
        boxes.forEachIndexed { i, b ->
            val lit = i == current
            r.set(b.l, b.t, b.r, b.b)
            canvas.drawRoundRect(r, corner, corner, if (lit) litFill else fill)
            canvas.drawRoundRect(r, corner, corner, if (lit) litEdge else edge)
            label.color = if (lit) accent else text
            canvas.drawText("${i + 1}", b.cx, b.cy - (label.descent() + label.ascent()) / 2, label)
            if (monitors[i].primary) {
                // A dot along the top: the main monitor (the one with the panel).
                canvas.drawCircle(b.cx, b.t + 4 * density, 1.5f * density, label)
            }
        }
    }

    override fun onTouchEvent(e: MotionEvent): Boolean {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> return true
            MotionEvent.ACTION_UP -> {
                val i = monitorAt(boxes, e.x, e.y, 10 * density)
                if (i != null) {
                    if (i != current) onPick(i)
                    performClick()
                }
            }
        }
        return true
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }

    override fun onInitializeAccessibilityNodeInfo(info: android.view.accessibility.AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        info.className = android.widget.Button::class.java.name
    }

    /** TalkBack's double tap has no position: it shows the next monitor. */
    override fun performAccessibilityAction(action: Int, arguments: android.os.Bundle?): Boolean {
        if (action == android.view.accessibility.AccessibilityNodeInfo.ACTION_CLICK && monitors.size > 1) {
            onPick((current + 1) % monitors.size)
            return true
        }
        return super.performAccessibilityAction(action, arguments)
    }
}
