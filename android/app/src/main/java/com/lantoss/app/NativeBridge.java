package com.lantoss.app;

/**
 * Thin JNI bridge. All transfer, discovery and TLS work lives in Rust.
 *
 * <p>The native methods are intentionally static and the class is kept from
 * obfuscation so the exported symbols remain
 * {@code Java_com_lantoss_app_NativeBridge_start/stop}.
 */
public final class NativeBridge {
    static {
        System.loadLibrary("lantoss");
    }

    private NativeBridge() {}

    public static native int start(
            String configDir,
            String downloadDir,
            String alias,
            int apiPort,
            int uiPort);

    public static native void stop();
}
