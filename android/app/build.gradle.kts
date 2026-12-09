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
        minSdk = 33
        targetSdk = 37
        versionCode = 1
        versionName = "0.10.0-dev"
        ndk { abiFilters += listOf("arm64-v8a") }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }
    buildFeatures { compose = true }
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
    testImplementation(libs.junit)
}
