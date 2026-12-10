package com.sonic3d.viewer

import android.view.Surface

object SonicBridge {
    init {
        System.loadLibrary("sonic_android")
    }

    external fun nativeCreate(surface: Surface, width: Int, height: Int): Long
    external fun nativeDestroy(handle: Long)
    external fun nativeResize(handle: Long, width: Int, height: Int)
    external fun nativeRenderFrame(handle: Long, dt: Float): Boolean

    external fun nativeOrbit(handle: Long, dx: Float, dy: Float)
    external fun nativePan(handle: Long, dx: Float, dy: Float)
    external fun nativeZoom(handle: Long, scaleFactor: Float)
    external fun nativePick(handle: Long, x: Float, y: Float): Int
    external fun nativeFocusOrReset(handle: Long)

    external fun nativeSetRenderMode(handle: Long, mode: Int)
    external fun nativeSetProjection(handle: Long, ortho: Boolean)
    external fun nativeSetTheme(handle: Long, dark: Boolean)
    external fun nativeSetOverlay(handle: Long, overlayId: Int, enabled: Boolean)
    external fun nativeApplyCameraPreset(handle: Long, presetId: Int)

    external fun nativeToggleNodeVisibility(handle: Long, nodeId: Int)
    external fun nativeToggleIsolateNode(handle: Long, nodeId: Int)
    external fun nativeSelectNode(handle: Long, nodeId: Int)

    external fun nativeLoadModelBytes(handle: Long, name: String, ext: String, data: ByteArray): String
    external fun nativeGetSceneSnapshotJson(handle: Long): String
}
