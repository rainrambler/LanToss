package com.lantoss.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.util.Log

/**
 * Keeps the process (and therefore the Rust discovery/TLS listener) alive while
 * the app is in the background. The actual server lives in Rust; this service
 * owns the Android lifecycle, Wi-Fi multicast lock and notification.
 */
class LanTossService : Service() {
    private var multicastLock: WifiManager.MulticastLock? = null
    private var wifiLock: WifiManager.WifiLock? = null

    override fun onCreate() {
        super.onCreate()
        createChannel()
        val notification = buildNotification()
        if (Build.VERSION.SDK_INT >= 34) {
            startForeground(
                NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC,
            )
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
        acquireNetworkLocks()
        Thread {
            try {
                LanTossRuntime.ensureStarted(applicationContext)
            } catch (error: Throwable) {
                Log.e(TAG, "Unable to start the LanToss daemon", error)
            }
        }.start()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopSelf()
            return START_NOT_STICKY
        }
        Thread {
            try {
                LanTossRuntime.ensureStarted(applicationContext)
            } catch (error: Throwable) {
                Log.e(TAG, "Unable to start the LanToss daemon", error)
            }
        }.start()
        return START_STICKY
    }

    override fun onDestroy() {
        releaseNetworkLocks()
        try {
            LanTossRuntime.stop()
        } catch (error: Throwable) {
            Log.e(TAG, "Unable to stop the LanToss daemon", error)
        }
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun acquireNetworkLocks() {
        try {
            val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
                ?: return
            multicastLock = wifi.createMulticastLock("lantoss:multicast").apply {
                setReferenceCounted(false)
                acquire()
            }
            @Suppress("DEPRECATION")
            wifiLock = wifi.createWifiLock(
                WifiManager.WIFI_MODE_FULL_HIGH_PERF,
                "lantoss:wifi",
            ).apply {
                setReferenceCounted(false)
                acquire()
            }
        } catch (error: Throwable) {
            Log.w(TAG, "Unable to acquire Wi-Fi locks", error)
        }
    }

    private fun releaseNetworkLocks() {
        try {
            multicastLock?.release()
        } catch (_: Throwable) {
        }
        try {
            wifiLock?.release()
        } catch (_: Throwable) {
        }
        multicastLock = null
        wifiLock = null
    }

    private fun createChannel() {
        if (Build.VERSION.SDK_INT < 26) return
        val manager = getSystemService(NotificationManager::class.java)
        val channel = NotificationChannel(
            CHANNEL_ID,
            getString(R.string.app_name),
            NotificationManager.IMPORTANCE_LOW,
        ).apply {
            description = "局域网文件接收服务"
            setShowBadge(false)
        }
        manager.createNotificationChannel(channel)
    }

    private fun buildNotification(): Notification {
        val openIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val openPending = PendingIntent.getActivity(
            this,
            1,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val stopIntent = Intent(this, LanTossService::class.java).setAction(ACTION_STOP)
        val stopPending = PendingIntent.getService(
            this,
            2,
            stopIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        return Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_stat_lantoss)
            .setContentTitle("LanToss 正在运行")
            .setContentText("局域网文件接收已就绪")
            .setContentIntent(openPending)
            .setOngoing(true)
            .addAction(Notification.Action.Builder(null, "停止", stopPending).build())
            .build()
    }

    companion object {
        private const val TAG = "LanTossService"
        private const val CHANNEL_ID = "lantoss_transfers"
        private const val NOTIFICATION_ID = 53317
        const val ACTION_STOP = "com.lantoss.app.STOP"

        fun start(context: Context) {
            val intent = Intent(context, LanTossService::class.java)
            if (Build.VERSION.SDK_INT >= 26) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }
    }
}
