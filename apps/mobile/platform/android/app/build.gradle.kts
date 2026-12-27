// Packages the native library that scripts/build-android.sh puts into
// src/main/jniLibs. The Java beside it is what Android tells only to Java.
plugins {
    id("com.android.application")
}

fun setting(name: String): String? = providers.environmentVariable(name).orNull?.takeIf { it.isNotBlank() }

android {
    namespace = "app.milesandmemories"
    compileSdk = 36
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "app.milesandmemories"
        minSdk = 26
        targetSdk = 36
        versionCode = setting("MM_BUILD_NUMBER")?.toInt() ?: 1
        versionName = setting("MM_VERSION") ?: "0.1.0"
    }

    signingConfigs {
        // Present only where the keystore's secrets are: the release workflow.
        setting("MM_KEYSTORE")?.let { keystore ->
            create("release") {
                storeFile = file(keystore)
                storePassword = setting("MM_KEYSTORE_PASSWORD")
                keyAlias = setting("MM_KEY_ALIAS")
                keyPassword = setting("MM_KEY_PASSWORD")
            }
        }
    }

    buildTypes {
        debug {
            applicationIdSuffix = ".debug"
            versionNameSuffix = "-debug"
        }
        release {
            // Without the key the APK stays unsigned, and no device installs
            // it: it never falls back to the debug key.
            signingConfig = signingConfigs.findByName("release")
        }
    }
}
