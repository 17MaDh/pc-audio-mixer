buildscript {
    dependencies {
        // The Android plugin brings its own, older Kotlin. The Compose and
        // serialization plugins below must match the version used.
        classpath(libs.kotlin.gradle)
    }
}

plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.kotlin.compose) apply false
    alias(libs.plugins.kotlin.serialization) apply false
}
