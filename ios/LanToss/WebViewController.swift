import UIKit
import WebKit

/// Presents the same embedded web UI as desktop and Android inside WKWebView.
/// Rust owns the local HTTP server; the injected script hides desktop-only
/// controls and adds a native "received files" button.
final class WebViewController: UIViewController,
    WKNavigationDelegate,
    WKUIDelegate,
    WKScriptMessageHandler {

    private static let background = UIColor(
        red: 8.0 / 255.0,
        green: 8.0 / 255.0,
        blue: 10.0 / 255.0,
        alpha: 1.0
    )

    private static let mobileJS = """
    (function () {
      function openReceivedFiles() {
        if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.lantoss) {
          window.webkit.messageHandlers.lantoss.postMessage('openFiles');
        }
      }
      window.openFolder = openReceivedFiles;
      if (window.__lantossMobileInstalled) return;
      window.__lantossMobileInstalled = true;

      var folderButton = document.getElementById('chooseFolderBtn');
      if (folderButton) folderButton.style.display = 'none';
      var directoryInput = document.getElementById('downloadDirInput');
      if (directoryInput) {
        directoryInput.readOnly = true;
        directoryInput.title = 'Received files are saved in Files > LanToss > Received';
      }
      var openFolderInput = document.getElementById('openFolderInput');
      if (openFolderInput && openFolderInput.closest) {
        var row = openFolderInput.closest('.switch-row');
        if (row) row.style.display = 'none';
      }

      // Intercept the UI's "Open folder" buttons directly instead of relying
      // solely on the overridden global openFolder(). Capturing the click
      // before the page's own handlers also stops the POST to /open, which is
      // a no-op on iOS.
      document.addEventListener('click', function (event) {
        var target = event.target;
        if (!target || !target.closest) return;
        var button = target.closest(
          '[data-transfer-action="open"], [data-history-action="open"]'
        );
        if (!button) return;
        event.preventDefault();
        event.stopPropagation();
        openReceivedFiles();
      }, true);

      if (document.getElementById('openFilesBtn')) return;
      var actions = document.querySelector('.topbar-actions');
      if (!actions) return;
      var button = document.createElement('button');
      button.className = 'icon-button';
      button.id = 'openFilesBtn';
      button.type = 'button';
      button.title = 'Open received files';
      button.setAttribute('aria-label', 'Open received files');
      button.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true">' +
        '<path d="M3 7a2 2 0 0 1 2-2h4l2 2h6a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"/></svg>';
      button.addEventListener('click', openReceivedFiles);
      actions.insertBefore(button, actions.firstChild);
    })();
    """

    private var webView: WKWebView!
    private var overlayStack: UIStackView!
    private let spinner = UIActivityIndicatorView(style: .large)
    private let messageLabel = UILabel()
    private let retryButton = UIButton(type: .system)
    private var isLoadingServer = false

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = Self.background
        configureWebView()
        configureOverlay()
        startRuntimeAndLoad()
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        showForegroundNoticeIfNeeded()
    }

    override var preferredStatusBarStyle: UIStatusBarStyle {
        .lightContent
    }

    /// Called when the scene becomes active again after the daemon was stopped
    /// (for example after the brief background grace period expired).
    func ensureRunningAndReloadIfNeeded() {
        let port = LanTossRuntime.shared.currentPort
        if port > 0 {
            if let current = webView.url,
               current.host == "127.0.0.1",
               current.port == Int(port) {
                LanTossBonjour.shared.start()
                return
            }
            loadUI(port: port)
            LanTossBonjour.shared.start()
        } else {
            startRuntimeAndLoad()
        }
    }

    private func configureWebView() {
        let configuration = WKWebViewConfiguration()
        let contentController = WKUserContentController()
        contentController.addUserScript(
            WKUserScript(
                source: Self.mobileJS,
                injectionTime: .atDocumentEnd,
                forMainFrameOnly: true
            )
        )
        contentController.add(WeakScriptMessageHandler(target: self), name: "lantoss")
        configuration.userContentController = contentController
        configuration.defaultWebpagePreferences.allowsContentJavaScript = true
        configuration.websiteDataStore = .default()
        configuration.allowsInlineMediaPlayback = true

        webView = WKWebView(frame: .zero, configuration: configuration)
        webView.isOpaque = false
        webView.backgroundColor = Self.background
        webView.scrollView.backgroundColor = Self.background
        webView.navigationDelegate = self
        webView.uiDelegate = self
        webView.translatesAutoresizingMaskIntoConstraints = false
        webView.isHidden = true
        view.addSubview(webView)
        NSLayoutConstraint.activate([
            webView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            webView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            webView.topAnchor.constraint(equalTo: view.topAnchor),
            webView.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
    }

    private func configureOverlay() {
        spinner.color = .white
        spinner.hidesWhenStopped = true

        messageLabel.textColor = UIColor(white: 0.75, alpha: 1.0)
        messageLabel.font = .preferredFont(forTextStyle: .footnote)
        messageLabel.numberOfLines = 0
        messageLabel.textAlignment = .center
        messageLabel.isHidden = true

        retryButton.setTitle("Retry", for: .normal)
        retryButton.setTitleColor(
            UIColor(red: 229.0 / 255.0, green: 72.0 / 255.0, blue: 77.0 / 255.0, alpha: 1.0),
            for: .normal
        )
        retryButton.titleLabel?.font = .preferredFont(forTextStyle: .headline)
        retryButton.isHidden = true
        retryButton.addTarget(self, action: #selector(retryTapped), for: .touchUpInside)

        overlayStack = UIStackView(arrangedSubviews: [spinner, messageLabel, retryButton])
        overlayStack.axis = .vertical
        overlayStack.alignment = .center
        overlayStack.spacing = 14
        overlayStack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(overlayStack)
        NSLayoutConstraint.activate([
            overlayStack.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            overlayStack.centerYAnchor.constraint(equalTo: view.centerYAnchor),
            overlayStack.leadingAnchor.constraint(
                greaterThanOrEqualTo: view.leadingAnchor,
                constant: 24
            ),
            overlayStack.trailingAnchor.constraint(
                lessThanOrEqualTo: view.trailingAnchor,
                constant: -24
            ),
            messageLabel.widthAnchor.constraint(lessThanOrEqualToConstant: 420),
        ])
    }

    private func startRuntimeAndLoad() {
        if isLoadingServer { return }
        isLoadingServer = true
        showLoading()
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let port = LanTossRuntime.shared.startIfNeeded()
            let error = LanTossRuntime.shared.lastError
            DispatchQueue.main.async {
                guard let self = self else { return }
                self.isLoadingServer = false
                if port > 0 {
                    self.loadUI(port: port)
                    LanTossBonjour.shared.start()
                } else {
                    self.showError(error ?? "Unable to start the LanToss core.")
                }
            }
        }
    }

    private func loadUI(port: Int32) {
        guard let url = URL(string: "http://127.0.0.1:\(port)/") else {
            showError("Invalid local UI address.")
            return
        }
        showWebView()
        webView.load(URLRequest(url: url))
    }

    private func showLoading() {
        overlayStack.isHidden = false
        view.bringSubviewToFront(overlayStack)
        spinner.isHidden = false
        spinner.startAnimating()
        messageLabel.isHidden = true
        retryButton.isHidden = true
        webView.isHidden = true
    }

    private func showError(_ message: String) {
        overlayStack.isHidden = false
        view.bringSubviewToFront(overlayStack)
        spinner.stopAnimating()
        spinner.isHidden = true
        webView.isHidden = true
        messageLabel.text = message
        messageLabel.isHidden = false
        retryButton.isHidden = false
    }

    private func showWebView() {
        spinner.stopAnimating()
        overlayStack.isHidden = true
        webView.isHidden = false
    }

    @objc private func retryTapped() {
        startRuntimeAndLoad()
    }

    private func openReceivedFiles() {
        let directory = LanTossRuntime.shared.downloadDirectory
        if !FileManager.default.fileExists(atPath: directory.path) {
            try? FileManager.default.createDirectory(
                at: directory,
                withIntermediateDirectories: true
            )
        }
        let picker = UIDocumentPickerViewController(forExporting: [directory], asCopy: true)
        picker.modalPresentationStyle = .formSheet
        present(picker, animated: true)
    }

    private func showForegroundNoticeIfNeeded() {
        let key = "LanToss.ForegroundNoticeShown"
        let defaults = UserDefaults.standard
        if defaults.bool(forKey: key) { return }
        defaults.set(true, forKey: key)
        let chinese = Locale.preferredLanguages.first?.hasPrefix("zh") ?? false
        let title = chinese ? "使用提示" : "Before you start"
        let message = chinese
            ? "LanToss 仅在应用处于前台时收发文件。传输过程中请保持应用打开；切到后台后，系统最多会再给约 30 秒完成当前传输。请允许「本地网络」权限，以便发现同一 Wi-Fi 下的设备。"
            : "LanToss transfers files only while the app is in the foreground. Keep it open during a transfer; after switching away, iOS grants about 30 seconds to finish. Allow Local Network access to discover devices on the same Wi-Fi."
        let alert = UIAlertController(title: title, message: message, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: chinese ? "知道了" : "Got it", style: .default))
        present(alert, animated: true)
    }

    // MARK: - WKScriptMessageHandler

    func userContentController(
        _ userContentController: WKUserContentController,
        didReceive message: WKScriptMessage
    ) {
        guard message.name == "lantoss" else { return }
        if let action = message.body as? String, action == "openFiles" {
            openReceivedFiles()
        }
    }

    // MARK: - WKNavigationDelegate

    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction,
        decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
    ) {
        guard let url = navigationAction.request.url else {
            decisionHandler(.allow)
            return
        }
        let scheme = url.scheme?.lowercased() ?? ""
        if scheme == "about" || scheme == "blob" || scheme == "data" {
            decisionHandler(.allow)
            return
        }
        if scheme == "http" || scheme == "https" {
            if url.host == "127.0.0.1" || url.host == "localhost" {
                decisionHandler(.allow)
                return
            }
        }
        UIApplication.shared.open(url, options: [:], completionHandler: nil)
        decisionHandler(.cancel)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        webView.evaluateJavaScript(Self.mobileJS, completionHandler: nil)
    }

    func webView(
        _ webView: WKWebView,
        didFailProvisionalNavigation navigation: WKNavigation!,
        withError error: Error
    ) {
        if (error as NSError).code == NSURLErrorCancelled { return }
        showError("Unable to load the LanToss UI: \(error.localizedDescription)")
    }

    func webView(
        _ webView: WKWebView,
        createWebViewWith configuration: WKWebViewConfiguration,
        for navigationAction: WKNavigationAction,
        windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        if let url = navigationAction.request.url {
            webView.load(URLRequest(url: url))
        }
        return nil
    }

    // MARK: - WKUIDelegate

    func webView(
        _ webView: WKWebView,
        runJavaScriptAlertPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping () -> Void
    ) {
        let alert = UIAlertController(title: nil, message: message, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default) { _ in
            completionHandler()
        })
        present(alert, animated: true)
    }

    func webView(
        _ webView: WKWebView,
        runJavaScriptConfirmPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping (Bool) -> Void
    ) {
        let alert = UIAlertController(title: nil, message: message, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "Cancel", style: .cancel) { _ in
            completionHandler(false)
        })
        alert.addAction(UIAlertAction(title: "OK", style: .default) { _ in
            completionHandler(true)
        })
        present(alert, animated: true)
    }

    deinit {
        webView?.configuration.userContentController.removeScriptMessageHandler(forName: "lantoss")
    }
}

/// WKUserContentController retains its handlers; keeping a weak proxy avoids a
/// retain cycle with the view controller.
private final class WeakScriptMessageHandler: NSObject, WKScriptMessageHandler {
    weak var target: WKScriptMessageHandler?

    init(target: WKScriptMessageHandler) {
        self.target = target
    }

    func userContentController(
        _ userContentController: WKUserContentController,
        didReceive message: WKScriptMessage
    ) {
        target?.userContentController(userContentController, didReceive: message)
    }
}
