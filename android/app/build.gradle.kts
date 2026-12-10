import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// libghostty-vt (vendor/ghostty, the desktop's terminal parser) built by Zig for Android and
// wrapped by native/vt_jni.c; see native/build-vt.sh.
val vtJniDir = layout.buildDirectory.dir("vt-jni")
val buildVt = tasks.register<Exec>("buildVt") {
    val script = rootProject.file("native/build-vt.sh")
    inputs.file(script)
    inputs.file(rootProject.file("native/vt_jni.c"))
    inputs.file(rootProject.file("native/vt_abi.zig"))
    outputs.dir(vtJniDir)
    commandLine("bash", script.absolutePath, vtJniDir.get().asFile.absolutePath)
}

android {
    namespace = "com.optermix.app"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        // Reserved in M09 (docs/android/RESERVED-IDS.md); permanent at the first Play upload.
        applicationId = "com.optermix.app"
        // Android 10: the oldest version the app is tested on (the owner's Galaxy J8). 0.10.0 and
        // 0.11.0 needed Android 13 (33). What differs below 13 is in docs/ANDROID-APP.md.
        minSdk = 29
        targetSdk = 37
        // The version as a number that only goes up: minor * 100 + patch (0.11.0 is 1100; 0.10.0 was 1).
        versionCode = 1100
        versionName = "0.11.0"
        // 64-bit and 32-bit ARM (many phones of the Android 10 years run a 32-bit system).
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a") }
        // Device tests (the owner's phone or tablet over adb) against a sandbox Hub:
        //   ./gradlew connectedDebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.hub=http://127.0.0.1:<port> ...
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    // The release key is never in the repository: a properties file outside it (storeFile,
    // storePassword, keyAlias, keyPassword) is named by -Poptermix.signing=<file> or by the
    // environment variable OPTERMIX_SIGNING. Without it `assembleRelease` gives an unsigned APK
    // (what CI builds); see docs/ANDROID-APP.md, "Building a release".
    val signingFile = ((findProperty("optermix.signing") as String?) ?: System.getenv("OPTERMIX_SIGNING"))?.let { file(it) }?.takeIf { it.isFile }
    if (signingFile != null) {
        val props = Properties().apply { signingFile.inputStream().use { load(it) } }
        signingConfigs {
            create("release") {
                storeFile = file(props.getProperty("storeFile"))
                storePassword = props.getProperty("storePassword")
                keyAlias = props.getProperty("keyAlias")
                keyPassword = props.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        debug {
            // A package of its own (com.optermix.app.debug): a debug build and the device tests
            // never replace, or on finishing remove, the released app installed on the same
            // device with its pairing. (On 2026-12-10 a test run did exactly that.)
            applicationIdSuffix = ".debug"
        }
        release {
            // Not shrunk in 0.10.0: the JNI shim and the signature library are used as they are.
            isMinifyEnabled = false
            if (signingFile != null) signingConfig = signingConfigs.getByName("release")
        }
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
    sourceSets["main"].jniLibs.directories.add(vtJniDir.get().asFile.absolutePath)
    packaging { jniLibs { useLegacyPackaging = false } }
}

tasks.named("preBuild") { dependsOn(buildVt) }

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.compose.ui.tooling.preview)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.okhttp)
    implementation(libs.tink.android)
    implementation(libs.androidx.camera.camera2)
    implementation(libs.androidx.camera.lifecycle)
    implementation(libs.androidx.camera.view)
    implementation(libs.zxing.core)
    testImplementation(libs.junit)
    testImplementation(libs.org.json)
    androidTestImplementation(platform(libs.compose.bom))
    androidTestImplementation(libs.compose.ui.test.junit4)
    androidTestImplementation(libs.androidx.test.runner)
    androidTestImplementation(libs.androidx.test.ext.junit)
    debugImplementation(libs.compose.ui.test.manifest)
}
