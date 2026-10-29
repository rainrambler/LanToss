plugins {
    id("com.android.application")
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

    buildTypes {
        release {
            isMinifyEnabled = false
            // Sideload-ready release build signed with the local debug key.
            // Replace with a private release keystore before publishing.
            signingConfig = signingConfigs.getByName("debug")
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
