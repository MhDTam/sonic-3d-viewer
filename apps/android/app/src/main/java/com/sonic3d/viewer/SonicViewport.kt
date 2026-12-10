package com.sonic3d.viewer

import android.annotation.SuppressLint
import android.content.Context
import android.view.Choreographer
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import kotlin.math.hypot

/**
 * Native SurfaceView hosting the Rust wgpu engine with event-driven Choreographer pacing
 * (0% GPU usage when idle) and refined multi-touch orbit/pan/pinch gestures.
 */
class SonicSurfaceView(
    context: Context,
    private val onEngineReady: (Long) -> Unit,
    private val onPickChanged: () -> Unit,
) : SurfaceView(context), SurfaceHolder.Callback, Choreographer.FrameCallback {

    var nativeHandle: Long = 0L
        private set

    private var frameScheduled = false
    private var lastFrameNanos = 0L

    // Multi-touch gesture state (prevents sudden jumps on pointer transitions)
    private var lastX = 0f
    private var lastY = 0f
    private var downX = 0f
    private var downY = 0f
    private var lastSpan = 0f
    private var lastMidX = 0f
    private var lastMidY = 0f
    private var pointerCountPrev = 0
    private var lastTapMs = 0L

    init {
        holder.addCallback(this)
    }

    fun requestRender() {
        if (!frameScheduled && nativeHandle != 0L) {
            frameScheduled = true
            Choreographer.getInstance().postFrameCallback(this)
        }
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        val w = width.coerceAtLeast(1)
        val h = height.coerceAtLeast(1)
        nativeHandle = SonicBridge.nativeCreate(holder.surface, w, h)
        lastFrameNanos = System.nanoTime()
        onEngineReady(nativeHandle)
        requestRender()
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        if (nativeHandle != 0L) {
            SonicBridge.nativeResize(nativeHandle, width, height)
            requestRender()
        }
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        Choreographer.getInstance().removeFrameCallback(this)
        frameScheduled = false
        if (nativeHandle != 0L) {
            SonicBridge.nativeDestroy(nativeHandle)
            nativeHandle = 0L
        }
    }

    override fun doFrame(frameTimeNanos: Long) {
        frameScheduled = false
        val handle = nativeHandle
        if (handle == 0L) return

        val dt = ((frameTimeNanos - lastFrameNanos).coerceIn(1_000_000L, 100_000_000L)) / 1e9f
        lastFrameNanos = frameTimeNanos

        val needsMore = SonicBridge.nativeRenderFrame(handle, dt)
        if (needsMore) {
            requestRender()
        }
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean {
        val handle = nativeHandle
        if (handle == 0L) return false

        val count = event.pointerCount
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = event.x
                downY = event.y
                lastX = event.x
                lastY = event.y
                pointerCountPrev = 1
            }

            MotionEvent.ACTION_POINTER_DOWN -> {
                if (count >= 2) {
                    lastSpan = span(event)
                    lastMidX = (event.getX(0) + event.getX(1)) * 0.5f
                    lastMidY = (event.getY(0) + event.getY(1)) * 0.5f
                }
                pointerCountPrev = count
            }

            MotionEvent.ACTION_MOVE -> {
                if (count == 1 && pointerCountPrev == 1) {
                    val dx = event.x - lastX
                    val dy = event.y - lastY
                    SonicBridge.nativeOrbit(handle, dx, dy)
                    lastX = event.x
                    lastY = event.y
                    requestRender()
                } else if (count >= 2) {
                    val curSpan = span(event)
                    val midX = (event.getX(0) + event.getX(1)) * 0.5f
                    val midY = (event.getY(0) + event.getY(1)) * 0.5f
                    if (pointerCountPrev >= 2) {
                        if (lastSpan > 10f && curSpan > 10f) {
                            SonicBridge.nativeZoom(handle, curSpan / lastSpan)
                        }
                        SonicBridge.nativePan(handle, midX - lastMidX, midY - lastMidY)
                        requestRender()
                    }
                    lastSpan = curSpan
                    lastMidX = midX
                    lastMidY = midY
                }
                pointerCountPrev = count
            }

            MotionEvent.ACTION_POINTER_UP -> {
                // Re-anchor remaining finger so lifting 1 of 2 fingers never jumps the camera
                val remainingIdx = if (event.actionIndex == 0) 1 else 0
                if (remainingIdx < event.pointerCount) {
                    lastX = event.getX(remainingIdx)
                    lastY = event.getY(remainingIdx)
                }
                pointerCountPrev = (count - 1).coerceAtLeast(0)
            }

            MotionEvent.ACTION_UP -> {
                val moved = hypot((event.x - downX).toDouble(), (event.y - downY).toDouble())
                if (moved < 18.0 && pointerCountPrev == 1) {
                    val now = System.currentTimeMillis()
                    if (now - lastTapMs < 320L) {
                        SonicBridge.nativeFocusOrReset(handle)
                        lastTapMs = 0L
                    } else {
                        SonicBridge.nativePick(handle, event.x, event.y)
                        onPickChanged()
                        lastTapMs = now
                    }
                    requestRender()
                }
                pointerCountPrev = 0
            }
        }
        return true
    }

    private fun span(e: MotionEvent): Float {
        return hypot(
            (e.getX(1) - e.getX(0)).toDouble(),
            (e.getY(1) - e.getY(0)).toDouble()
        ).toFloat()
    }
}
