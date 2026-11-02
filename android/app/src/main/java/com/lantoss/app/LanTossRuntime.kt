package com.lantoss.app

import android.content.Context
import android.os.Build
import java.io.File

/**
 * Keeps the one-process Rust daemon alive and gives both the Activity and the
 * foreground service a single idempotent entry point.
 */
object LanTossRuntime {
    @Volatile
    private var uiPort: Int = -1

    @Volatile
    private var publicStorage: Boolean = false

    @Synchronized
    fun ensureStarted(context: Context): Int {
        if (uiPort > 0) return uiPort

        val appContext = context.applicationContext
        val configDir = File(appContext.filesDir, "lantoss").apply { mkdirs() }
        val downloadDir = AndroidStorage.saveRoot(appContext)
        val alias = Build.MODEL
            ?.trim()
            ?.takeIf { it.isNotEmpty() }
            ?: "Android 设备"

        publicStorage = AndroidStorage.isPublic(appContext)
        uiPort = NativeBridge.start(
            configDir.absolutePath,
            downloadDir.absolutePath,
            alias,
            53317,
            53318,
        )
        return uiPort
    }

    /** Restart the daemon so it picks up a changed save directory. */
    @Synchronized
    fun restart(context: Context): Int {
        stop()
        return ensureStarted(context)
    }

    @Synchronized
    fun stop() {
        if (uiPort > 0) {
            NativeBridge.stop()
            uiPort = -1
        }
    }

    fun currentPort(): Int = uiPort

    /** True when the daemon was started with the public Download folder. */
    fun usesPublicStorage(): Boolean = publicStorage

    fun downloadDirectory(context: Context): File = AndroidStorage.saveRoot(context)
}
