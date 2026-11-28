// Maven Central берём с зеркала repo1.maven.org: в этой среде разрешён
// именно он, а не repo.maven.apache.org. Артефакты те же.
pluginManagement {
    repositories {
        google()
        maven { url = uri("https://repo1.maven.org/maven2") }
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositories {
        google()
        maven { url = uri("https://repo1.maven.org/maven2") }
    }
}

rootProject.name = "dispersonality"
include(":app")
