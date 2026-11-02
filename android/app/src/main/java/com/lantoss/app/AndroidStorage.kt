package com.lantoss.app

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.Settings
import android.util.Log
import java.io.File

/**
 * Where received files are stored.
 *
 * Since Android 10 shared storage is scoped: writing to the public `Download`
 * folder with a plain file path only works when the process holds "all files
 * access" (API 30+) or the legacy `WRITE_EXTERNAL_STORAGE` grant (API 29 and
 * older). The Rust core writes with `std::fs` and therefore cannot use
 * MediaStore content URIs, so the shell asks for the broad permission once and
 * silently falls back to the app-specific directory when it is missing.
 */
object AndroidStorage {
    private const val TAG = "LanTossStorage"

    /** Public `Download` folder, e.g. `/storage/emulated/0/Download`. */
    @Suppress("DEPRECATION")
    fun publicDownloads(): File =
        Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)

    /** App-specific fallback, `.Android/data/<pkg>/files/Download`. */
    fun appDownloads(context: Context): File =
        context.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS)
            ?: File(context.filesDir, "Download")

    /** True when plain paths may be written into the public Download folder. */
    fun hasPublicAccess(context: Context): Boolean =
        if (Build.VERSION.SDK_INT >= 30) {
            Environment.isExternalStorageManager()
        } else {
            context.checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) ==
                PackageManager.PERMISSION_GRANTED
        }

    /**
     * Base directory handed to the Rust daemon. Falls back to the app directory
     * whenever the public folder is not writable, so receiving never breaks.
     */
    fun saveRoot(context: Context): File {
        val public = publicDownloads()
        if (hasPublicAccess(context) && ensureWritable(public)) return public
        val fallback = appDownloads(context)
        ensureWritable(fallback)
        return fallback
    }

    fun isPublic(context: Context): Boolean =
        saveRoot(context).absolutePath == publicDownloads().absolutePath

    fun currentPath(context: Context): String = saveRoot(context).absolutePath

    /** Settings screen where the user can grant "all files access" (API 30+). */
    fun accessSettingsIntent(context: Context): Intent? {
        if (Build.VERSION.SDK_INT < 30) return null
        val direct = Intent(
            Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
            Uri.fromParts("package", context.packageName, null),
        )
        if (direct.resolveActivity(context.packageManager) != null) return direct
        return Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION)
    }

    private fun ensureWritable(dir: File): Boolean = try {
        if (!dir.isDirectory) dir.mkdirs()
        val probe = File(dir, ".lantoss-write-${System.currentTimeMillis()}")
        probe.createNewFile()
        probe.delete()
        true
    } catch (error: Throwable) {
        Log.w(TAG, "目录不可写: ${dir.absolutePath}", error)
        false
    }
}
