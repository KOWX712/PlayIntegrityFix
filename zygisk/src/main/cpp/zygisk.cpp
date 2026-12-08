#include "zygisk.hpp"
#include "module_prop.hpp"
#include "pif_config.hpp"
#include "property_virtualizer.hpp"

#include <algorithm>
#include <android/log.h>
#include <atomic>
#include <fcntl.h>
#include <jni.h>
#include <string>
#include <string_view>
#include <sys/socket.h>
#include <sys/system_properties.h>
#include <sys/time.h>
#include <unistd.h>
#include <vector>

#define LOGD(...) __android_log_print(ANDROID_LOG_DEBUG, "PIF", __VA_ARGS__)
#define LOGE(...) __android_log_print(ANDROID_LOG_ERROR, "PIF", __VA_ARGS__)

#define MODULE_DIR "/data/adb/modules/playintegrityfix"
#define DEX_PATH MODULE_DIR "/classes.dex"
#define DEFAULT_PIF MODULE_DIR "/pif.prop"
#define CUSTOM_PIF "/data/adb/pif.prop"
#define SCRIPT_ONLY_FLAG "/data/adb/pif_script_only"

#define VENDING_PACKAGE "com.android.vending"
#define DROIDGUARD_PACKAGE "com.google.android.gms.unstable"

namespace {

constexpr uint8_t COMMAND_BOOT_INIT = 1;
constexpr uint8_t COMMAND_LOAD_PAYLOAD = 2;
constexpr int PAYLOAD_TIMEOUT_MS = 5000;

enum class TargetProcess : uint8_t {
    GmsUnstable = 1,
    Vending = 2,
};

enum class InjectResult : uint8_t {
    Failure = 0,
    Success = 1,
    Skipped = 2,
};

JNIEnv *gEnv = nullptr;
pif::Config gConfig;
std::vector<uint8_t> gDexBytes;
std::atomic<bool> gGmsVirtualizerFailed{false};

pif::ModuleProp &moduleProp() {
    static pif::ModuleProp instance(MODULE_DIR, SCRIPT_ONLY_FLAG);
    return instance;
}


ssize_t xread(int fd, void *buffer, size_t countToRead) {
    ssize_t totalRead = 0;
    char *currentBuf = static_cast<char *>(buffer);
    size_t remainingBytes = countToRead;

    while (remainingBytes > 0) {
        const ssize_t ret = TEMP_FAILURE_RETRY(read(fd, currentBuf, remainingBytes));
        if (ret < 0) {
            return -1;
        }
        if (ret == 0) {
            break;
        }

        currentBuf += ret;
        totalRead += ret;
        remainingBytes -= ret;
    }

    return totalRead;
}

ssize_t xwrite(int fd, const void *buffer, size_t countToWrite) {
    ssize_t totalWritten = 0;
    const char *currentBuf = static_cast<const char *>(buffer);
    size_t remainingBytes = countToWrite;

    while (remainingBytes > 0) {
        const ssize_t ret = TEMP_FAILURE_RETRY(write(fd, currentBuf, remainingBytes));
        if (ret < 0) {
            return -1;
        }
        if (ret == 0) {
            break;
        }

        currentBuf += ret;
        totalWritten += ret;
        remainingBytes -= ret;
    }

    return totalWritten;
}

bool readExact(int fd, void *buffer, size_t size) {
    return xread(fd, buffer, size) == static_cast<ssize_t>(size);
}

bool writeExact(int fd, const void *buffer, size_t size) {
    return xwrite(fd, buffer, size) == static_cast<ssize_t>(size);
}

void applySocketTimeout(int fd) {
    const timeval timeout{
            .tv_sec = PAYLOAD_TIMEOUT_MS / 1000,
            .tv_usec = static_cast<suseconds_t>((PAYLOAD_TIMEOUT_MS % 1000) * 1000),
    };

    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &timeout, sizeof(timeout));
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &timeout, sizeof(timeout));
}

bool readFileBytes(const char *path, std::vector<uint8_t> &out) {
    out.clear();

    const int file = open(path, O_RDONLY | O_CLOEXEC);
    if (file < 0) {
        return false;
    }

    std::vector<uint8_t> buffer(4096);
    ssize_t bytes = 0;
    while ((bytes = TEMP_FAILURE_RETRY(read(file, buffer.data(), buffer.size()))) > 0) {
        out.insert(out.end(), buffer.begin(), buffer.begin() + bytes);
    }

    close(file);
    return bytes == 0 && !out.empty();
}

bool loadPropBytes(std::vector<uint8_t> &out) {
    if (readFileBytes(CUSTOM_PIF, out)) {
        return true;
    }
    return readFileBytes(DEFAULT_PIF, out);
}

bool writeVector(int fd, const std::vector<uint8_t> &buffer) {
    const uint32_t size = static_cast<uint32_t>(buffer.size());
    if (!writeExact(fd, &size, sizeof(size))) {
        return false;
    }
    return size == 0 || writeExact(fd, buffer.data(), size);
}

bool readVector(int fd, std::vector<uint8_t> &buffer) {
    uint32_t size = 0;
    if (!readExact(fd, &size, sizeof(size))) {
        return false;
    }

    buffer.resize(size);
    return size == 0 || readExact(fd, buffer.data(), size);
}

std::string propMapToJson() {
    std::string json = "{";
    bool first = true;
    for (const auto &[key, value] : gConfig.propMap) {
        if (!first) {
            json += ",";
        }
        first = false;
        json += "\"" + key + "\":\"" + value + "\"";
    }
    json += "}";
    return json;
}

void doSpoofVending() {
    constexpr int requestSdk = 32;

    jclass buildVersionClass = gEnv->FindClass("android/os/Build$VERSION");
    if (buildVersionClass == nullptr) {
        LOGE("Build.VERSION class not found");
        gEnv->ExceptionClear();
        return;
    }

    jfieldID sdkIntFieldId = gEnv->GetStaticFieldID(buildVersionClass, "SDK_INT", "I");
    if (sdkIntFieldId == nullptr) {
        LOGE("SDK_INT field not found");
        gEnv->ExceptionClear();
        gEnv->DeleteLocalRef(buildVersionClass);
        return;
    }

    const int oldValue = gEnv->GetStaticIntField(buildVersionClass, sdkIntFieldId);
    const int targetSdk = std::min(oldValue, requestSdk);
    if (oldValue == targetSdk) {
        gEnv->DeleteLocalRef(buildVersionClass);
        return;
    }

    gEnv->SetStaticIntField(buildVersionClass, sdkIntFieldId, targetSdk);
    if (gEnv->ExceptionCheck()) {
        gEnv->ExceptionDescribe();
        gEnv->ExceptionClear();
        LOGE("SDK_INT field not accessible (JNI Exception)");
    } else {
        LOGD("[SDK_INT]: %d -> %d", oldValue, targetSdk);
    }

    gEnv->DeleteLocalRef(buildVersionClass);
}

void updateBuildFields() {
    jclass buildClass = gEnv->FindClass("android/os/Build");
    jclass versionClass = gEnv->FindClass("android/os/Build$VERSION");
    if (buildClass == nullptr || versionClass == nullptr) {
        gEnv->ExceptionClear();
        return;
    }

    for (const auto &[key, value] : gConfig.propMap) {
        jclass targetClass = buildClass;
        jfieldID fieldId = gEnv->GetStaticFieldID(buildClass, key.c_str(), "Ljava/lang/String;");
        if (gEnv->ExceptionCheck()) {
            gEnv->ExceptionClear();
            fieldId = gEnv->GetStaticFieldID(versionClass, key.c_str(), "Ljava/lang/String;");
            targetClass = versionClass;
            if (gEnv->ExceptionCheck()) {
                gEnv->ExceptionClear();
                continue;
            }
        }

        jstring jValue = gEnv->NewStringUTF(value.c_str());
        gEnv->SetStaticObjectField(targetClass, fieldId, jValue);
        if (gEnv->ExceptionCheck()) {
            gEnv->ExceptionClear();
            gEnv->DeleteLocalRef(jValue);
            continue;
        }

        LOGD("Set '%s' to '%s'", key.c_str(), value.c_str());
        gEnv->DeleteLocalRef(jValue);
    }

    gEnv->DeleteLocalRef(versionClass);
    gEnv->DeleteLocalRef(buildClass);
}

void injectDex() {
    if (gDexBytes.empty()) {
        LOGD("[INJECT] No dex payload available");
        return;
    }

    jclass classLoaderClass = gEnv->FindClass("java/lang/ClassLoader");
    jmethodID getSystemClassLoader = gEnv->GetStaticMethodID(
            classLoaderClass, "getSystemClassLoader", "()Ljava/lang/ClassLoader;");
    jobject systemClassLoader = gEnv->CallStaticObjectMethod(classLoaderClass, getSystemClassLoader);
    if (gEnv->ExceptionCheck()) {
        gEnv->ExceptionDescribe();
        gEnv->ExceptionClear();
        return;
    }

    jobject dexBuffer = gEnv->NewDirectByteBuffer(gDexBytes.data(), static_cast<jlong>(gDexBytes.size()));
    jclass inMemoryClassLoaderClass = gEnv->FindClass("dalvik/system/InMemoryDexClassLoader");
    jmethodID inMemoryClassLoaderInit = gEnv->GetMethodID(
            inMemoryClassLoaderClass, "<init>", "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V");
    jobject dexClassLoader = gEnv->NewObject(
            inMemoryClassLoaderClass, inMemoryClassLoaderInit, dexBuffer, systemClassLoader);
    if (gEnv->ExceptionCheck()) {
        gEnv->ExceptionDescribe();
        gEnv->ExceptionClear();
        return;
    }

    jmethodID loadClass = gEnv->GetMethodID(
            classLoaderClass, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;");
    jstring entryClassName = gEnv->NewStringUTF("es.chiteroman.playintegrityfix.EntryPoint");
    jobject entryClassObject = gEnv->CallObjectMethod(dexClassLoader, loadClass, entryClassName);
    if (gEnv->ExceptionCheck()) {
        gEnv->ExceptionDescribe();
        gEnv->ExceptionClear();
        return;
    }

    jclass entryPointClass = static_cast<jclass>(entryClassObject);
    jmethodID entryInit = gEnv->GetStaticMethodID(entryPointClass, "init", "(Ljava/lang/String;ZZZ)V");
    const std::string json = propMapToJson();
    jstring jsonString = gEnv->NewStringUTF(json.c_str());
    gEnv->CallStaticVoidMethod(entryPointClass, entryInit, jsonString, gConfig.spoofProvider,
                               gConfig.spoofSignature, gConfig.spoofBuild);
    if (gEnv->ExceptionCheck()) {
        gEnv->ExceptionDescribe();
        gEnv->ExceptionClear();
    }

    gEnv->DeleteLocalRef(jsonString);
    gEnv->DeleteLocalRef(entryClassObject);
    gEnv->DeleteLocalRef(entryClassName);
    gEnv->DeleteLocalRef(dexClassLoader);
    gEnv->DeleteLocalRef(inMemoryClassLoaderClass);
    gEnv->DeleteLocalRef(dexBuffer);
    gEnv->DeleteLocalRef(systemClassLoader);
    gEnv->DeleteLocalRef(classLoaderClass);
}

void syncBootModuleProp(int fd) {
    if (fd < 0) {
        return;
    }

    applySocketTimeout(fd);
    if (writeExact(fd, &COMMAND_BOOT_INIT, sizeof(COMMAND_BOOT_INIT))) {
        bool ack = false;
        (void) readExact(fd, &ack, sizeof(ack));
    }
    close(fd);
}

bool requestPayload(int fd, TargetProcess target) {
    if (fd < 0) {
        return false;
    }

    applySocketTimeout(fd);

    const uint8_t targetByte = static_cast<uint8_t>(target);
    bool ok = writeExact(fd, &COMMAND_LOAD_PAYLOAD, sizeof(COMMAND_LOAD_PAYLOAD));
    ok = ok && writeExact(fd, &targetByte, sizeof(targetByte));

    bool companionOk = false;
    ok = ok && readExact(fd, &companionOk, sizeof(companionOk));
    if (!ok || !companionOk) {
        return false;
    }

    ok = readConfig(fd, gConfig);
    if (ok && gConfig.needsDex()) {
        ok = readVector(fd, gDexBytes);
    } else {
        gDexBytes.clear();
    }

    if (!ok) {
        gDexBytes.clear();
        gConfig = {};
        return false;
    }
    return true;
}

void reportInjectResult(int fd, InjectResult result) {
    if (fd < 0) {
        return;
    }

    const uint8_t resultByte = static_cast<uint8_t>(result);
    if (writeExact(fd, &resultByte, sizeof(resultByte))) {
        bool ack = false;
        (void) readExact(fd, &ack, sizeof(ack));
    }
}

void companion(int fd) {
    applySocketTimeout(fd);

    uint8_t command = 0;
    if (!readExact(fd, &command, sizeof(command))) {
        return;
    }

    auto &modProp = moduleProp();

    if (command == COMMAND_BOOT_INIT) {
        gGmsVirtualizerFailed.store(false, std::memory_order_relaxed);
        const bool synced = modProp.syncInitialStatus();
        writeExact(fd, &synced, sizeof(synced));
        return;
    }

    if (command != COMMAND_LOAD_PAYLOAD) {
        const bool ok = false;
        writeExact(fd, &ok, sizeof(ok));
        return;
    }

    uint8_t rawTarget = 0;
    if (!readExact(fd, &rawTarget, sizeof(rawTarget))) {
        return;
    }
    const auto target = static_cast<TargetProcess>(rawTarget);

    if (modProp.isScriptOnly()) {
        gGmsVirtualizerFailed.store(false, std::memory_order_relaxed);
        modProp.update(pif::ModuleProp::Status::ScriptOnly);
        const bool ok = false;
        writeExact(fd, &ok, sizeof(ok));
        return;
    }

    std::vector<uint8_t> propBytes;
    std::vector<uint8_t> dexBytes;
    pif::Config config;

    bool ok = loadPropBytes(propBytes);
    if (ok) {
        const std::string_view propView(reinterpret_cast<const char *>(propBytes.data()), propBytes.size());
        config = pif::parseConfig(propView);
    }
    if (ok && config.needsDex()) {
        ok = readFileBytes(DEX_PATH, dexBytes);
    }

    if (!ok) {
        modProp.update(pif::ModuleProp::Status::InjectFailure);
        writeExact(fd, &ok, sizeof(ok));
        return;
    }

    ok = writeExact(fd, &ok, sizeof(ok));
    ok = ok && writeConfig(fd, config);
    if (ok && config.needsDex()) {
        ok = writeVector(fd, dexBytes);
    }

    if (!ok) {
        LOGE("[COMPANION] failed to send payload");
        modProp.update(pif::ModuleProp::Status::InjectFailure);
        return;
    }

    uint8_t rawResult = static_cast<uint8_t>(InjectResult::Failure);
    if (!readExact(fd, &rawResult, sizeof(rawResult))) {
        LOGE("[COMPANION] failed to read injection result");
        modProp.update(pif::ModuleProp::Status::InjectFailure);
        return;
    }

    const auto result = static_cast<InjectResult>(rawResult);
    if (result == InjectResult::Failure) {
        if (target == TargetProcess::GmsUnstable) {
            gGmsVirtualizerFailed.store(true, std::memory_order_relaxed);
        }
        modProp.update(pif::ModuleProp::Status::InjectFailure);
    } else if (result == InjectResult::Success) {
        if (target == TargetProcess::GmsUnstable) {
            gGmsVirtualizerFailed.store(false, std::memory_order_relaxed);
            modProp.update(pif::ModuleProp::Status::InjectSuccess);
        } else if (!gGmsVirtualizerFailed.load(std::memory_order_relaxed)) {
            modProp.update(pif::ModuleProp::Status::InjectSuccess);
        } else {
            modProp.update(pif::ModuleProp::Status::InjectFailure);
        }
    } else {
        if (target == TargetProcess::GmsUnstable) {
            gGmsVirtualizerFailed.store(false, std::memory_order_relaxed);
        }
        modProp.syncCurrentStatus();
    }

    const bool ack = true;
    writeExact(fd, &ack, sizeof(ack));
}

}

using namespace zygisk;

class PlayIntegrityFix : public ModuleBase {
public:
    void onLoad(Api *api_, JNIEnv *env_) override {
        api = api_;
        env = env_;
    }

    void preAppSpecialize(AppSpecializeArgs *args) override {
        payloadLoaded = false;
        isGmsUnstable = false;
        isVending = false;
        gConfig = {};
        gDexBytes.clear();

        if (!args) {
            api->setOption(DLCLOSE_MODULE_LIBRARY);
            return;
        }

        std::string dir;
        std::string name;

        const char *rawDir = env->GetStringUTFChars(args->app_data_dir, nullptr);
        if (rawDir) {
            dir = rawDir;
            env->ReleaseStringUTFChars(args->app_data_dir, rawDir);
        }

        const char *rawName = env->GetStringUTFChars(args->nice_name, nullptr);
        if (rawName) {
            name = rawName;
            env->ReleaseStringUTFChars(args->nice_name, rawName);
        }

        const std::string_view appDir(dir);
        const bool isGms = appDir.ends_with("/com.google.android.gms") || appDir.ends_with("/com.android.vending");
        if (!isGms) {
            api->setOption(DLCLOSE_MODULE_LIBRARY);
            return;
        }

        api->setOption(FORCE_DENYLIST_UNMOUNT);

        const std::string_view niceName(name);
        isGmsUnstable = niceName == DROIDGUARD_PACKAGE;
        isVending = niceName == VENDING_PACKAGE;
        if (!isGmsUnstable && !isVending) {
            api->setOption(DLCLOSE_MODULE_LIBRARY);
            return;
        }

        const TargetProcess target = isGmsUnstable ? TargetProcess::GmsUnstable : TargetProcess::Vending;
        const int companionFd = api->connectCompanion();
        payloadLoaded = requestPayload(companionFd, target);
        if (!payloadLoaded) {
            if (companionFd >= 0) {
                close(companionFd);
            }
            api->setOption(DLCLOSE_MODULE_LIBRARY);
            return;
        }

        InjectResult injectResult = InjectResult::Skipped;
        if (isGmsUnstable) {
            bool propVirtOk = true;
            if (gConfig.spoofProps) {
                propVirtOk = pif::property_virtualizer::install(gConfig);
                if (!propVirtOk) {
                    LOGE("[PROP-VIRT] unavailable; property spoofing disabled for this process");
                }
            }
            const bool hasWork = gConfig.spoofProps || gConfig.spoofBuild || gConfig.needsDex();
            if (!propVirtOk) {
                injectResult = InjectResult::Failure;
            } else if (hasWork) {
                injectResult = InjectResult::Success;
            }
        } else if (isVending) {
            if (gConfig.spoofVendingBuild || gConfig.spoofVendingSdk) {
                injectResult = InjectResult::Success;
            }
        }

        reportInjectResult(companionFd, injectResult);
        close(companionFd);
    }

    void postAppSpecialize(const AppSpecializeArgs *args) override {
        if (!payloadLoaded) {
            return;
        }

        gEnv = env;

        if (isGmsUnstable) {
            if (gConfig.spoofBuild) {
                updateBuildFields();
            }

            if (gConfig.needsDex()) {
                injectDex();
            } else {
                LOGD("[INJECT] Dex payload skipped because spoofProvider and spoofSignature are false");
            }

        } else if (isVending) {
            if (gConfig.spoofVendingBuild) {
                updateBuildFields();
            } else if (gConfig.spoofVendingSdk) {
                doSpoofVending();
            }
        }
    }

    void preServerSpecialize(ServerSpecializeArgs *args) override {
        syncBootModuleProp(api->connectCompanion());
        api->setOption(DLCLOSE_MODULE_LIBRARY);
    }

private:
    Api *api = nullptr;
    JNIEnv *env = nullptr;
    bool payloadLoaded = false;
    bool isGmsUnstable = false;
    bool isVending = false;
};

REGISTER_ZYGISK_MODULE(PlayIntegrityFix)
REGISTER_ZYGISK_COMPANION(companion)
