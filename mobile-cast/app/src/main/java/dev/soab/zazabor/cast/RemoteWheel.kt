package dev.soab.zazabor.cast

import android.content.Context
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Shader
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import dev.soab.zazabor.cast.RemoteProto.Input

/**
 * The scroll wheel between the trackpad's Left and Right buttons (the touches go to [WheelRoll]):
 * a ridged strip shaded like a mouse wheel, whose ridges roll with the finger. Each notch ticks
 * under the finger, and the strip lights up while it's held. As the side scroller (`side`), the
 * slim strip along the trackpad's edge, it only scrolls up and down and a tap does nothing; a flick
 * there keeps scrolling and slows down, and a touch stops it. Quicker slides scroll further on both.
 */
class WheelView(context: Context, private val side: Boolean = false, send: (Input) -> Unit) : View(context) {
    private val density = resources.displayMetrics.density
    private val wheel = WheelRoll(
        notchPx = 22f * density,
        slop = 6f * density,
        upDownOnly = side,
        tapButton = if (side) null else 2,
        flings = side,
        pxPerDp = density,
        send = send,
    )
    private var lastFrame = 0L
    private val fling = object : Runnable {
        override fun run() {
            val now = android.os.SystemClock.uptimeMillis()
            val ms = (now - lastFrame).coerceIn(1L, 50L).toFloat()
            lastFrame = now
            wheel.flingStep(ms)
            invalidate()
            if (wheel.flinging) postOnAnimation(this)
        }
    }
    private val corner = 14f * density
    private val ridgeGap = 7f * density
    private val ridgeH = 2f * density
    private val box = RectF()
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = context.getColor(R.color.surface_high) }
    private val ridge = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0x2EFFFFFF }
    private val shade = Paint(Paint.ANTI_ALIAS_FLAG)
    private val edge = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = density
    }
    private val outline = context.getColor(R.color.outline)
    private val accent = context.getColor(R.color.accent)
    private var held = false

    init {
        contentDescription = if (side) "Side scroller: slide up or down to scroll" else "Scroll wheel: drag up or down, or sideways, to scroll; tap for a middle click"
        isHapticFeedbackEnabled = true
    }

    override fun onDetachedFromWindow() {
        removeCallbacks(fling)
        super.onDetachedFromWindow()
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        box.set(density / 2, density / 2, w - density / 2, h - density / 2)
        // Darker at the sides, lighter in the middle: a cylinder seen from above.
        shade.shader = LinearGradient(0f, 0f, w.toFloat(), 0f, intArrayOf(0x66000000, 0x14FFFFFF, 0x66000000), null, Shader.TileMode.CLAMP)
    }

    override fun onDraw(canvas: Canvas) {
        canvas.drawRoundRect(box, corner, corner, fill)
        canvas.save()
        canvas.clipRect(box.left, box.top + corner / 2, box.right, box.bottom - corner / 2)
        val inset = width * 0.18f
        val offset = ((wheel.roll % ridgeGap) + ridgeGap) % ridgeGap
        var y = box.top + offset - ridgeGap
        while (y < box.bottom) {
            canvas.drawRect(box.left + inset, y, box.right - inset, y + ridgeH, ridge)
            y += ridgeGap
        }
        canvas.restore()
        canvas.drawRoundRect(box, corner, corner, shade)
        edge.color = if (held) accent else outline
        canvas.drawRoundRect(box, corner, corner, edge)
    }

    override fun onTouchEvent(e: MotionEvent): Boolean {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                parent?.requestDisallowInterceptTouchEvent(true)
                removeCallbacks(fling)
                wheel.down(e.eventTime, e.x, e.y)
                held = true
                invalidate()
            }
            MotionEvent.ACTION_MOVE -> {
                if (wheel.move(e.x, e.y, e.eventTime) > 0) performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
                invalidate()
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                wheel.up(e.eventTime, cancelled = e.actionMasked == MotionEvent.ACTION_CANCEL)
                held = false
                invalidate()
                if (wheel.flinging) {
                    lastFrame = android.os.SystemClock.uptimeMillis()
                    postOnAnimation(fling)
                }
            }
        }
        return true
    }
}
