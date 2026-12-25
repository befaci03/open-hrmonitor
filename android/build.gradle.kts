import com.android.build.api.dsl.ApplicationExtension
import com.android.build.gradle.BaseExtension
import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import org.jetbrains.kotlin.gradle.tasks.KotlinCompile

plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.android.library) apply false
    alias(libs.plugins.kotlin.android) apply false
}

// Cargo.toml is the single place where the version is written down.
val appVersion = Regex("""(?m)^version = "(\d+)\.(\d+)\.(\d+)"""")
    .find(rootDir.resolve("../Cargo.toml").readText())!!
    .destructured
val (major, minor, patch) = appVersion

subprojects {
    plugins.withId("com.android.base") {
        extensions.configure<BaseExtension> {
            compileSdkVersion(36)
            compileOptions {
                sourceCompatibility = JavaVersion.VERSION_17
                targetCompatibility = JavaVersion.VERSION_17
            }
        }
    }
    tasks.withType<KotlinCompile>().configureEach {
        compilerOptions.jvmTarget = JvmTarget.JVM_17
    }
    plugins.withId("com.android.application") {
        extensions.configure<ApplicationExtension> {
            defaultConfig {
                versionName = "$major.$minor.$patch"
                versionCode = major.toInt() * 10_000 + minor.toInt() * 100 + patch.toInt()
            }
            signingConfigs {
                // Set these to sign with your own key. Without them the debug key is used, which
                // is fine for installing the apps yourself.
                System.getenv("HRM_KEYSTORE")?.let { path ->
                    create("release") {
                        storeFile = file(path)
                        storePassword = System.getenv("HRM_KEYSTORE_PASSWORD")
                        keyAlias = System.getenv("HRM_KEY_ALIAS")
                        keyPassword = System.getenv("HRM_KEY_PASSWORD") ?: System.getenv("HRM_KEYSTORE_PASSWORD")
                    }
                }
            }
            buildTypes.getByName("release") {
                isMinifyEnabled = true
                isShrinkResources = true
                proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
                signingConfig = signingConfigs.findByName("release") ?: signingConfigs.getByName("debug")
            }
        }
    }
}
