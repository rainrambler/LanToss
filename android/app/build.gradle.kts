import java.util.Properties

plugins {
    id("com.android.application")
}

// Private release signing. Environment variables take precedence, then
// android/keystore.properties (git-ignored). If neither is configured the
// release build keeps using the debug key, which is what CI currently does.
val signingProperties = Properties()
val keystorePropertiesFile = rootProject.file("keystore.properties")
if (keystorePropertiesFile.isFile) {
    keystorePropertiesFile.inputStream().use { signingProperties.load(it) }
}

fun signingValue(envName: String, propertyName: String): String? =
    System.getenv(envName)
        ?: signingProperties.getProperty(propertyName)
            ?.trim()
            ?.takeIf { it.isNotEmpty() }

val releaseKeystore = signingValue("LANTOSS_KEYSTORE_FILE", "keystore.file")
val releaseStorePassword = signingValue("LANTOSS_STORE_PASSWORD", "keystore.storePassword")
val releaseKeyAlias = signingValue("LANTOSS_KEY_ALIAS", "keystore.keyAlias")
val releaseKeyPassword = signingValue("LANTOSS_KEY_PASSWORD", "keystore.keyPassword")
val hasReleaseKeystore = listOf(
    releaseKeystore,
    releaseStorePassword,
    releaseKeyAlias,
    releaseKeyPassword,
).all { !it.isNullOrBlank() }

if (hasReleaseKeystore) {
    logger.lifecycle("Release signing: $releaseKeystore (alias=$releaseKeyAlias)")
} else {
    logger.lifecycle("Release signing: debug key (no private keystore configured)")
}

android {
    namespace = "com.lantoss.app"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.lantoss.app"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
    }

    signingConfigs {
        if (hasReleaseKeystore) {
            create("release") {
                storeFile = rootProject.file(releaseKeystore!!)
                storePassword = releaseStorePassword
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeyPassword
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = if (hasReleaseKeystore) {
                signingConfigs.getByName("release")
            } else {
                signingConfigs.getByName("debug")
            }
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
    }

    androidResources {
        noCompress += listOf("so")
    }
}

dependencies {
    // The Android shell deliberately uses only platform APIs. The Rust daemon
    // provides discovery, TLS and transfer logic, so no third-party runtime is
    // needed in the APK.
}
