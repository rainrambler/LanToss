package com.lantoss.app

import android.content.Context
import android.os.Build
import android.os.Environment
import java.io.File

/**
 * Keeps the one-process Rust daemon alive and gives both the Activity and the
 * foreground service a single idempotent entry point.
 */
object LanTossRuntime {
    @Volatile
    private var uiPort: Int = -1

    @Synchronized
    fun ensureStarted(context: Context): Int {
        if (uiPort > 0) return uiPort

        val appContext = context.applicationContext
        val configDir = File(appContext.filesDir, "lantoss").apply { mkdirs() }
        val external = appContext.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS)
        val downloadDir = File(external ?: appContext.filesDir, "LanToss").apply { mkdirs() }
        val alias = Build.MODEL
            ?.trim()
            ?.takeIf { it.isNotEmpty() }
            ?: "Android 设备"

        uiPort = NativeBridge.start(
            configDir.absolutePath,
            downloadDir.absolutePath,
            alias,
            53317,
            53318,
        )
        return uiPort
    }

    @Synchronized
    fun stop() {
        if (uiPort > 0) {
            NativeBridge.stop()
            uiPort = -1
        }
    }

    fun currentPort(): Int = uiPort

    fun downloadDirectory(context: Context): File {
        val external = context.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS)
        return File(external ?: context.filesDir, "LanToss")
    }
}
