package com.lantoss.app

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.DocumentsContract
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.webkit.JavascriptInterface
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.ProgressBar
import android.widget.Toast
import java.util.ArrayList

/**
 * Android shell for the same embedded UI that desktop users can open in a
 * browser. Rust owns discovery, mTLS and the file protocol; the WebView is only
 * the presentation layer. Using the WebView also gives Android's document
 * picker for free via onShowFileChooser.
 */
class MainActivity : Activity() {
    private lateinit var webView: WebView
    private lateinit var loading: ProgressBar
    private var filePathCallback: ValueCallback<Array<Uri>>? = null
    private var loadingServer = false
    private var storagePromptShown = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.statusBarColor = Color.rgb(8, 8, 10)
        window.navigationBarColor = Color.rgb(8, 8, 10)
        if (Build.VERSION.SDK_INT >= 23) {
            window.decorView.systemUiVisibility = 0
        }

        val root = FrameLayout(this)
        root.setBackgroundColor(Color.rgb(8, 8, 10))
        webView = WebView(this).apply {
            setBackgroundColor(Color.rgb(8, 8, 10))
            visibility = View.INVISIBLE
        }
        root.addView(
            webView,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT,
            ),
        )
        loading = ProgressBar(this).apply {
            visibility = View.VISIBLE
        }
        root.addView(
            loading,
            FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
                android.view.Gravity.CENTER,
            ),
        )
        setContentView(root)

        configureWebView()
        webView.addJavascriptInterface(AndroidBridge(), "LanTossAndroid")
        requestNotificationPermission()
        requestStorageAccess()
        LanTossService.start(this)
        startServerAndLoad()
    }

    override fun onResume() {
        super.onResume()
        // Returning from the "all files access" screen: restart the daemon so it
        // starts saving into the public Download folder.
        if (LanTossRuntime.currentPort() > 0 &&
            LanTossRuntime.usesPublicStorage() != AndroidStorage.isPublic(this)
        ) {
            startServerAndLoad(restart = true)
        }
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == STORAGE_PERMISSION_REQUEST &&
            grantResults.firstOrNull() == PackageManager.PERMISSION_GRANTED
        ) {
            startServerAndLoad(restart = true)
        }
    }

    override fun onNewIntent(intent: Intent?) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (webView.visibility != View.VISIBLE) {
            startServerAndLoad()
        }
    }

    override fun onBackPressed() {
        if (webView.canGoBack()) {
            webView.goBack()
        } else {
            moveTaskToBack(true)
        }
    }

    override fun onDestroy() {
        filePathCallback?.onReceiveValue(null)
        filePathCallback = null
        webView.destroy()
        super.onDestroy()
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode != FILE_CHOOSER_REQUEST) {
            super.onActivityResult(requestCode, resultCode, data)
            return
        }
        val callback = filePathCallback
        filePathCallback = null
        if (callback == null) return
        if (resultCode != RESULT_OK) {
            callback.onReceiveValue(null)
            return
        }
        callback.onReceiveValue(collectUris(data))
    }

    private fun configureWebView() {
        val settings = webView.settings
        settings.javaScriptEnabled = true
        settings.domStorageEnabled = true
        settings.allowFileAccess = false
        settings.allowContentAccess = true
        settings.loadsImagesAutomatically = true
        settings.mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
        settings.setSupportZoom(false)
        settings.builtInZoomControls = false
        settings.displayZoomControls = false
        settings.textZoom = 100
        settings.userAgentString = settings.userAgentString + " LanTossAndroid/0.1"

        webView.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(
                view: WebView?,
                request: WebResourceRequest?,
            ): Boolean {
                val url = request?.url ?: return false
                if (isLocalUrl(url)) return false
                try {
                    startActivity(Intent(Intent.ACTION_VIEW, url))
                } catch (error: Throwable) {
                    Log.w(TAG, "No activity for $url", error)
                }
                return true
            }

            override fun onPageFinished(view: WebView?, url: String?) {
                super.onPageFinished(view, url)
                view?.evaluateJavascript(MOBILE_JS, null)
            }
        }

        webView.webChromeClient = object : WebChromeClient() {
            override fun onShowFileChooser(
                webView: WebView?,
                filePathCallback: ValueCallback<Array<Uri>>?,
                fileChooserParams: FileChooserParams?,
            ): Boolean {
                this@MainActivity.filePathCallback?.onReceiveValue(null)
                this@MainActivity.filePathCallback = filePathCallback
                val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
                    addCategory(Intent.CATEGORY_OPENABLE)
                    type = "*/*"
                    putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
                return try {
                    startActivityForResult(
                        Intent.createChooser(intent, "选择要发送的文件"),
                        FILE_CHOOSER_REQUEST,
                    )
                    true
                } catch (error: Throwable) {
                    Log.e(TAG, "Unable to open document picker", error)
                    this@MainActivity.filePathCallback = null
                    filePathCallback?.onReceiveValue(null)
                    false
                }
            }
        }
    }

    private fun startServerAndLoad(restart: Boolean = false) {
        if (loadingServer) return
        loadingServer = true
        loading.visibility = View.VISIBLE
        webView.visibility = View.INVISIBLE
        Thread {
            var port = -1
            var message: String? = null
            try {
                if (restart) LanTossRuntime.restart(applicationContext)
                port = LanTossRuntime.ensureStarted(applicationContext)
            } catch (error: Throwable) {
                message = error.message ?: error.javaClass.simpleName
            }
            runOnUiThread {
                loadingServer = false
                loading.visibility = View.GONE
                if (isFinishing || isDestroyed) return@runOnUiThread
                if (port > 0) {
                    webView.visibility = View.VISIBLE
                    webView.loadUrl("http://127.0.0.1:$port/")
                } else {
                    showStartupError(message ?: "未知错误")
                }
            }
        }.start()
    }

    /**
     * Received files go to the public Download folder, which needs "all files
     * access" on Android 11+ (plain `WRITE_EXTERNAL_STORAGE` on Android 10 and
     * older). The permission is requested once per launch; without it the daemon
     * falls back to the app-specific folder.
     */
    private fun requestStorageAccess() {
        if (Build.VERSION.SDK_INT >= 30) {
            if (Environment.isExternalStorageManager()) return
            if (!storagePromptShown) {
                storagePromptShown = true
                showStorageDialog()
            }
        } else if (checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            requestPermissions(
                arrayOf(Manifest.permission.WRITE_EXTERNAL_STORAGE),
                STORAGE_PERMISSION_REQUEST,
            )
        }
    }

    private fun showStorageDialog() {
        if (isFinishing || isDestroyed) return
        AlertDialog.Builder(this)
            .setTitle("保存到「下载」目录")
            .setMessage(
                "接收的文件默认保存在手机公共的 Download 目录，用系统文件管理器就能直接浏览和分享。\n\n" +
                    "Android 11 起需要授予 LanToss「所有文件访问权限」才能写入该目录。" +
                    "如果暂不授权，文件会保存在应用私有目录（卸载应用时一并删除）。",
            )
            .setPositiveButton("去授权") { _, _ -> openStorageSettings() }
            .setNegativeButton("暂用应用目录", null)
            .show()
    }

    private fun openStorageSettings() {
        val intent = AndroidStorage.accessSettingsIntent(this)
        if (intent == null) {
            Toast.makeText(this, "当前系统不支持该权限设置页", Toast.LENGTH_SHORT).show()
            return
        }
        try {
            startActivity(intent)
        } catch (error: Throwable) {
            Log.w(TAG, "Unable to open storage settings", error)
            Toast.makeText(this, "无法打开权限设置页", Toast.LENGTH_SHORT).show()
        }
    }

    /** Opens the folder that received files go to, from the in-app toolbar button. */
    private fun openDownloadsFolder() {
        if (!AndroidStorage.hasPublicAccess(this)) {
            showStorageDialog()
            return
        }
        val candidates = listOf(
            Intent(Intent.ACTION_VIEW).setDataAndType(
                DocumentsContract.buildDocumentUri(EXTERNAL_STORAGE_AUTHORITY, "primary:Download"),
                DocumentsContract.Document.MIME_TYPE_DIR,
            ),
            Intent(
                Intent.ACTION_VIEW,
                Uri.parse("content://$EXTERNAL_STORAGE_AUTHORITY/root/primary"),
            ),
        )
        for (intent in candidates) {
            try {
                startActivity(intent)
                return
            } catch (error: Throwable) {
                Log.w(TAG, "Unable to open the Download folder", error)
            }
        }
        Toast.makeText(this, "没有可用的文件管理器，请手动打开 Download 目录", Toast.LENGTH_LONG).show()
    }

    private inner class AndroidBridge {
        @JavascriptInterface
        fun openDownloads() {
            runOnUiThread { openDownloadsFolder() }
        }

        @JavascriptInterface
        fun storagePath(): String = AndroidStorage.currentPath(this@MainActivity)
    }

    private fun showStartupError(message: String) {
        AlertDialog.Builder(this)
            .setTitle("LanToss 启动失败")
            .setMessage(message)
            .setPositiveButton("重试") { _, _ -> startServerAndLoad() }
            .setNegativeButton("退出") { _, _ -> finish() }
            .show()
    }

    private fun isLocalUrl(uri: Uri): Boolean {
        val host = uri.host ?: return false
        return host == "127.0.0.1" || host == "localhost"
    }

    private fun collectUris(data: Intent?): Array<Uri>? {
        if (data == null) return null
        val clip = data.clipData
        if (clip != null && clip.itemCount > 0) {
            val uris = ArrayList<Uri>(clip.itemCount)
            for (index in 0 until clip.itemCount) {
                uris.add(clip.getItemAt(index).uri)
            }
            return uris.toTypedArray()
        }
        return data.data?.let { arrayOf(it) }
    }

    private fun requestNotificationPermission() {
        if (Build.VERSION.SDK_INT >= 33 &&
            checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            requestPermissions(
                arrayOf(android.Manifest.permission.POST_NOTIFICATIONS),
                NOTIFICATION_PERMISSION_REQUEST,
            )
        }
    }

    companion object {
        private const val TAG = "LanTossActivity"
        private const val FILE_CHOOSER_REQUEST = 4001
        private const val NOTIFICATION_PERMISSION_REQUEST = 4002
        private const val STORAGE_PERMISSION_REQUEST = 4003
        private const val EXTERNAL_STORAGE_AUTHORITY = "com.android.externalstorage.documents"

        private val MOBILE_JS = """
            (function () {
              var folderButton = document.getElementById('chooseFolderBtn');
              if (folderButton) folderButton.style.display = 'none';
              var hint = document.querySelector('.dropzone > span');
              if (hint) hint.textContent = '从手机选择文件，支持多选';
              if (!window.LanTossAndroid || document.getElementById('openDownloadsBtn')) return;
              var actions = document.querySelector('.topbar-actions');
              if (!actions) return;
              var button = document.createElement('button');
              button.className = 'icon-button';
              button.id = 'openDownloadsBtn';
              button.type = 'button';
              button.title = '打开下载目录';
              button.setAttribute('aria-label', '打开下载目录');
              button.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true">' +
                '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h6a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"/></svg>';
              button.addEventListener('click', function () {
                window.LanTossAndroid.openDownloads();
              });
              actions.insertBefore(button, actions.firstChild);
            })();
        """.trimIndent()
    }
}
