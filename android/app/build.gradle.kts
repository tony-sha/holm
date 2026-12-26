plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
}

android {
    namespace = "app.holm"
    compileSdk = 35

    defaultConfig {
        applicationId = "app.holm"
        minSdk = 26
        targetSdk = 35
        versionCode = 7
        versionName = "1.0.0"

        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
    }

    val releaseKeystorePath = System.getenv("HOLM_ANDROID_KEYSTORE_PATH")?.takeIf { it.isNotBlank() }
    val releaseKeystorePassword = System.getenv("HOLM_ANDROID_KEYSTORE_PASSWORD")?.takeIf { it.isNotBlank() }
    val releaseKeyAlias = System.getenv("HOLM_ANDROID_KEY_ALIAS")?.takeIf { it.isNotBlank() }
    val releaseKeyPassword = System.getenv("HOLM_ANDROID_KEY_PASSWORD")?.takeIf { it.isNotBlank() }
    val releaseKeystoreFile = releaseKeystorePath?.let { file(it) }
    val hasReleaseSigning =
        releaseKeystoreFile != null &&
            releaseKeystoreFile.isFile &&
            releaseKeystorePassword != null &&
            releaseKeyAlias != null &&
            releaseKeyPassword != null

    signingConfigs {
        if (hasReleaseSigning) {
            create("release") {
                storeFile = releaseKeystoreFile
                storePassword = releaseKeystorePassword
                keyAlias = releaseKeyAlias
                keyPassword = releaseKeyPassword
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            if (hasReleaseSigning) {
                signingConfig = signingConfigs.getByName("release")
            }
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
        debug {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    packaging {
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
        }
    }

    testOptions {
        unitTests.isReturnDefaultValues = true
        // Item114 P1 layout regression renders real Compose nodes under Robolectric.
        unitTests.isIncludeAndroidResources = true
    }
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.activity.compose)

    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.ui)
    implementation(libs.androidx.ui.graphics)
    implementation(libs.androidx.ui.tooling.preview)
    implementation(libs.androidx.material3)
    implementation(libs.androidx.material.icons.extended)
    implementation(libs.androidx.navigation.compose)

    implementation(libs.kotlinx.coroutines.android)

    // Client-side networking only (Rust core stays strictly zero-network)
    implementation(libs.okhttp)

    // Local reminders and Android Keystore encrypted secret storage
    implementation(libs.androidx.work.runtime.ktx)
    implementation(libs.androidx.security.crypto)

    // Home screen widgets (Jetpack Glance, zero Google Play Services dependencies)
    implementation(libs.androidx.glance.appwidget)
    implementation(libs.androidx.glance.material3)

    // Pure open-source QR scanning (zero Google Play Services dependencies)
    implementation(libs.androidx.camera.core)
    implementation(libs.androidx.camera.camera2)
    implementation(libs.androidx.camera.lifecycle)
    implementation(libs.androidx.camera.view)
    implementation(libs.zxing.core)

    // JNA runtime required by UniFFI Kotlin bindings
    implementation("${libs.jna.get()}@aar")

    debugImplementation(libs.androidx.ui.tooling)

    testImplementation(libs.junit)
    testImplementation(libs.kotlinx.coroutines.test)
    testImplementation(libs.org.json)
    testImplementation(libs.robolectric)
    testImplementation(libs.androidx.ui.test.junit4)
    // ui-test-manifest contributes the ComponentActivity registration that
    // Robolectric's ActivityScenario resolves. A testImplementation manifest is
    // not merged into the unit-test variant manifest, so this must be a
    // debugImplementation: testDebugUnitTest runs the real-Compose layout
    // regression (Item114RowLayoutRobolectricTest) against the debug manifest.
    debugImplementation(libs.androidx.ui.test.manifest)
}

// The Robolectric Compose layout regression needs the debug-variant host
// activity from ui-test-manifest. Release unit tests compile the same shared
// sources but cannot resolve that activity; the deterministic glyph/width
// policy tests (Item114SubtitleWidthPolicyTest) run in BOTH variants.
tasks.withType(org.gradle.api.tasks.testing.Test::class.java)
    .matching { it.name == "testReleaseUnitTest" }
    .configureEach {
        exclude("**/Item114RowLayoutRobolectricTest.class")
    }
