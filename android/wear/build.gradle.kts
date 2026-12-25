plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
}

android {
    namespace = "io.github.befaci03.hrmonitor.wear"
    defaultConfig {
        applicationId = "io.github.befaci03.hrmonitor.wear"
        // Wear OS 2 and up. Galaxy watches start at 30 with the Watch4.
        minSdk = 25
        targetSdk = 35
    }
}

dependencies {
    implementation(project(":core"))
}
