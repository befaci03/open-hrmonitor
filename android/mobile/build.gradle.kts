plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
}

android {
    namespace = "io.github.befaci03.hrmonitor.mobile"
    defaultConfig {
        applicationId = "io.github.befaci03.hrmonitor.mobile"
        // Health Connect needs Android 8.
        minSdk = 26
        targetSdk = 35
    }
}

dependencies {
    implementation(project(":core"))
    implementation(libs.activity)
    implementation(libs.health.connect)
    testImplementation(libs.junit)
}
