@file:Suppress("UnstableApiUsage")

import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
}

tasks.register("generateModulePropHeader") {
    description = "Generate Module Prop Metadata Header"
    val propFile = project.rootDir.resolve("module/module.prop")
    val outputHeader = project.projectDir.resolve("src/main/cpp/module_prop_meta.hpp")

    inputs.file(propFile)
    outputs.file(outputHeader)

    doLast {
        val props = Properties().apply {
            propFile.bufferedReader(Charsets.UTF_8).use(::load)
        }

        fun requireProp(key: String): String = props.getProperty(key)?.trim() ?: error("'$key' not found in ${propFile.absolutePath}")

        fun escapeCpp(value: String): String = buildString(value.length) {
            for (ch in value) {
                when (ch) {
                    '\\' -> append("\\\\")
                    '"' -> append("\\\"")
                    '\n' -> append("\\n")
                    '\r' -> append("\\r")
                    '\t' -> append("\\t")
                    else -> append(ch)
                }
            }
        }

        val id = escapeCpp(requireProp("id"))
        val name = escapeCpp(requireProp("name"))
        val version = escapeCpp(requireProp("version"))
        val versionCode = escapeCpp(requireProp("versionCode"))
        val author = escapeCpp(requireProp("author"))
        val defaultDescription = escapeCpp(requireProp("description"))
        val updateJson = escapeCpp(props.getProperty("updateJson")?.trim().orEmpty())

        outputHeader.writeText(
            """
            #pragma once

            #include <string_view>

            namespace pif::module_prop_meta {
                inline constexpr std::string_view kId = "$id";
                inline constexpr std::string_view kName = "$name";
                inline constexpr std::string_view kVersion = "$version";
                inline constexpr std::string_view kVersionCode = "$versionCode";
                inline constexpr std::string_view kAuthor = "$author";
                inline constexpr std::string_view kDefaultDescription = "$defaultDescription";
                inline constexpr std::string_view kUpdateJson = "$updateJson";
            }
            """.trimIndent() + "\n",
            Charsets.UTF_8
        )
    }
}

tasks.named("preBuild") {
    dependsOn("generateModulePropHeader")
}

android {
    namespace = "es.chiteroman.playintegrityfix"
    ndkVersion = "30.0.16248370"
    buildToolsVersion = "37.0.0"

    compileSdk {
        version = release(37) {
            minorApiLevel = 2
        }
    }

    buildFeatures {
        prefab = true
    }

    packaging {
        resources {
            excludes += "**"
        }
    }

    defaultConfig {
        minSdk = 26
        multiDexEnabled = false

        externalNativeBuild {
            cmake {
                abiFilters(
                    "arm64-v8a",
                    "armeabi-v7a",
                    "x86_64"
                )

                arguments(
                    "-DCMAKE_BUILD_TYPE=Release",
                    "-DANDROID_STL=none",
                    "-DCMAKE_JOB_POOLS=compile=${Runtime.getRuntime().availableProcessors()}",
                    "-DCMAKE_INTERPROCEDURAL_OPTIMIZATION=ON",
                    "-DANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES=ON"
                )

                val commonFlags = setOf(
                    "-fno-exceptions",
                    "-fno-rtti",
                    "-fvisibility=hidden",
                    "-fvisibility-inlines-hidden",
                    "-ffunction-sections",
                    "-fdata-sections",
                    "-w"
                )

                cFlags += "-std=c23"
                cFlags += commonFlags

                cppFlags += "-std=c++26"
                cppFlags += commonFlags
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            multiDexEnabled = false
            proguardFiles += file("proguard-rules.pro")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_21
        targetCompatibility = JavaVersion.VERSION_21
    }

    externalNativeBuild {
        cmake {
            path("src/main/cpp/CMakeLists.txt")
            version = "4.1.2"
        }
    }
}

dependencies {
    implementation(libs.cxx)
    implementation(libs.hiddenapibypass)
}

afterEvaluate {
    tasks.named("assembleRelease") {
        finalizedBy(
            rootProject.tasks["copyZygiskFiles"],
            rootProject.tasks["zip"]
        )
    }
}