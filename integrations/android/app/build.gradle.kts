plugins {
    id("com.android.application") version "9.3.3"
    id("org.jetbrains.kotlin.plugin.compose") version "2.2.10"
}

android {
    namespace = "org.qubiqoin.mobile"
    compileSdk = 36
    defaultConfig {
        applicationId = "org.qubiqoin.mobile"
        minSdk = 28
        targetSdk = 36
        versionCode = 10
        versionName = "1.3.3"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk { abiFilters += listOf("arm64-v8a","x86_64") }
    }
    buildTypes {
        debug { applicationIdSuffix = ".dev" }
        release { isMinifyEnabled = false }
    }
    buildFeatures { compose = true }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
// A build without both Rust libraries would crash before the first screen.
val verifyEngine by tasks.registering {
    val libs = listOf("arm64-v8a", "x86_64").map {
        layout.projectDirectory.file("src/main/jniLibs/$it/libqbq_android.so").asFile
    }
    doLast {
        check(libs.all { it.isFile && it.length() > 0L }) {
            "Run engine/build.ps1 in integrations/android to build both native libraries."
        }
    }
}
tasks.named("preBuild") { dependsOn(verifyEngine) }

dependencies {
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.compose.ui:ui:1.10.4")
    implementation("androidx.compose.material3:material3:1.4.0")
    implementation("com.google.zxing:core:3.5.4")
    implementation("com.journeyapps:zxing-android-embedded:4.3.0") { isTransitive = false }
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("androidx.test:runner:1.7.0")
    // The emulator runs Android 37, where the old InputManager accessor is gone.
    androidTestImplementation("androidx.test.espresso:espresso-core:3.8.0-alpha04")
    androidTestImplementation("androidx.compose.ui:ui-test-junit4:1.10.4")
    debugImplementation("androidx.compose.ui:ui-test-manifest:1.10.4")
    testImplementation("org.json:json:20250517")
}
