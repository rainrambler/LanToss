import UIKit

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    private weak var webViewController: WebViewController?
    private var backgroundTask: UIBackgroundTaskIdentifier = .invalid

    func scene(
        _ scene: UIScene,
        willConnectTo session: UISceneSession,
        options connectionOptions: UIScene.ConnectionOptions
    ) {
        guard let windowScene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: windowScene)
        let controller = WebViewController()
        window.rootViewController = controller
        window.makeKeyAndVisible()
        self.window = window
        self.webViewController = controller
    }

    func sceneDidBecomeActive(_ scene: UIScene) {
        endBackgroundTask()
        webViewController?.ensureRunningAndReloadIfNeeded()
        if LanTossRuntime.shared.isRunning {
            LanTossBonjour.shared.start()
        }
    }

    func sceneDidEnterBackground(_ scene: UIScene) {
        endBackgroundTask()
        // iOS has no long-running foreground service. Ask for the usual short
        // grace period so an in-flight transfer can finish, then stop cleanly.
        backgroundTask = UIApplication.shared.beginBackgroundTask(withName: "LanTossTransfer") { [weak self] in
            guard let self = self, self.backgroundTask != .invalid else { return }
            LanTossBonjour.shared.stop()
            LanTossRuntime.shared.stop()
            self.endBackgroundTask()
        }
    }

    private func endBackgroundTask() {
        if backgroundTask != .invalid {
            UIApplication.shared.endBackgroundTask(backgroundTask)
            backgroundTask = .invalid
        }
    }
}
