import java.util.Properties
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Signature de publication : android/keystore.properties (jamais publié) ou variables d'environnement (GitHub).
val keyProps = Properties().apply {
    val f = rootProject.file("keystore.properties")
    if (f.exists()) f.inputStream().use { load(it) }
}
fun key(name: String): String? = (keyProps.getProperty(name) ?: System.getenv("RUSTNGO_" + name.uppercase()))?.takeIf { it.isNotBlank() }

// Numéro de version unique pour Windows, Linux et Android : celui de Cargo.toml.
val appVersion: String = Regex("^version\\s*=\\s*\"([0-9.]+)\"", RegexOption.MULTILINE)
    .find(rootProject.file("../Cargo.toml").readText())?.groupValues?.get(1) ?: "0.0.0"
val appVersionCode: Int = appVersion.split('.').map { it.toIntOrNull() ?: 0 }.let { (it.getOrElse(0) { 0 } * 10000) + (it.getOrElse(1) { 0 } * 100) + it.getOrElse(2) { 0 } }

android {
    namespace = "com.ardiiigamer.rustngo"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.ardiiigamer.rustngo"
        minSdk = 24
        targetSdk = 36
        // même numéro que la version publiée sur GitHub (Cargo.toml) : les mises à jour comparent les deux
        versionCode = appVersionCode
        versionName = appVersion
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64") }
    }

    signingConfigs {
        create("publication") {
            val store = key("storeFile")
            if (store != null) {
                storeFile = rootProject.file(store)
                storePassword = key("storePassword")
                keyAlias = key("keyAlias")
                keyPassword = key("keyPassword")
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = if (key("storeFile") != null) signingConfigs.getByName("publication") else signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    packaging { jniLibs { useLegacyPackaging = false } }
    lint { abortOnError = false }
}

kotlin {
    compilerOptions { jvmTarget.set(JvmTarget.JVM_17) }
}

dependencies {
    implementation("androidx.webkit:webkit:1.18.0")
}

// Le cœur Rust (moteur de blocage, sécurité) est compilé pour Android avec cargo-ndk.
val cargoNdk by tasks.registering(Exec::class) {
    group = "rust"
    description = "Compile android/rust en bibliothèques .so"
    workingDir = rootProject.file("rust")
    commandLine(
        "cargo", "ndk", "-t", "arm64-v8a", "-t", "armeabi-v7a", "-t", "x86_64", "--platform", "24",
        "-o", project.file("src/main/jniLibs").absolutePath, "build", "--release",
    )
    onlyIf { !project.hasProperty("sansRust") }
}

// Pages partagées avec la version Windows : Nouvel onglet et outil « Vols pas chers ».
val copyNewtab by tasks.registering(Copy::class) {
    from(rootProject.file("../ui/newtab.html"), rootProject.file("../ui/vols.html"), rootProject.file("../assets/airports.json"))
    into(project.file("src/main/assets"))
}

tasks.named("preBuild") { dependsOn(cargoNdk, copyNewtab) }
