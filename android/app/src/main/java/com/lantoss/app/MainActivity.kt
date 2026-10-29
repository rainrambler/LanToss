package com.lantoss.app

import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.ProgressBar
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
        requestNotificationPermission()
        LanTossService.start(this)
        startServerAndLoad()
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

    private fun startServerAndLoad() {
        if (loadingServer) return
        loadingServer = true
        loading.visibility = View.VISIBLE
        webView.visibility = View.INVISIBLE
        Thread {
            var port = -1
            var message: String? = null
            try {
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

        private val MOBILE_JS = """
            (function () {
              var folderButton = document.getElementById('chooseFolderBtn');
              if (folderButton) folderButton.style.display = 'none';
              var hint = document.querySelector('.dropzone > span');
              if (hint) hint.textContent = '从手机选择文件，支持多选';
            })();
        """.trimIndent()
    }
}
