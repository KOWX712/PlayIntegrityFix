#include "module_prop.hpp"

#include <cerrno>
#include <cstdio>
#include <cstring>
#include <fcntl.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <utility>

#ifdef __ANDROID__
#include <android/log.h>
#define LOGE(...) __android_log_print(ANDROID_LOG_ERROR, "PIF", __VA_ARGS__)
#else
#define LOGE(...) ((void) 0)
#endif

namespace pif {
    namespace {

        constexpr size_t kMaxPropReadSize = 64 * 1024;

        bool readFileString(const std::string &path, std::string &out) {
            out.clear();

            const int fd = open(path.c_str(), O_RDONLY | O_CLOEXEC | O_NOFOLLOW);
            if (fd < 0) {
                return false;
            }

            char buffer[1024];
            ssize_t bytes = 0;
            while (true) {
                bytes = read(fd, buffer, sizeof(buffer));
                if (bytes < 0) {
                    if (errno == EINTR) {
                        continue;
                    }
                    close(fd);
                    out.clear();
                    return false;
                }
                if (bytes == 0) {
                    break;
                }
                if (out.size() + static_cast<size_t>(bytes) > kMaxPropReadSize) {
                    close(fd);
                    out.clear();
                    return false;
                }
                out.append(buffer, static_cast<size_t>(bytes));
            }

            close(fd);
            return true;
        }

        bool writeAll(int fd, const char *data, size_t size) {
            size_t written = 0;
            while (written < size) {
                const ssize_t ret = write(fd, data + written, size - written);
                if (ret < 0) {
                    if (errno == EINTR) {
                        continue;
                    }
                    return false;
                }
                if (ret == 0) {
                    return false;
                }
                written += static_cast<size_t>(ret);
            }
            return true;
        }

        bool fsyncRetry(int fd) {
            while (fsync(fd) != 0) {
                if (errno == EINTR) {
                    continue;
                }
                return false;
            }
            return true;
        }

    } // namespace

    ModuleProp::ModuleProp(std::string moduleDir, std::string scriptOnlyFlag)
            : moduleDir_(std::move(moduleDir)),
              propPath_(moduleDir_ + "/module.prop"),
              updateFlagPath_(moduleDir_ + "/update"),
              scriptOnlyFlagPath_(std::move(scriptOnlyFlag)) {}

    bool ModuleProp::hasUpdateFlag() const {
        return access(updateFlagPath_.c_str(), F_OK) == 0;
    }

    bool ModuleProp::isScriptOnly() const {
        return access(scriptOnlyFlagPath_.c_str(), F_OK) == 0;
    }

    std::string ModuleProp::descriptionFor(Status status) {
        std::string_view prefix;
        switch (status) {
            case Status::Default:
                break;
            case Status::ScriptOnly:
                prefix = scriptOnlyDescription;
                break;
            case Status::InjectSuccess:
                prefix = injectSuccessDescription;
                break;
            case Status::InjectFailure:
                prefix = failureDescription;
                break;
            case Status::Updated:
                prefix = updateDescription;
                break;
        }
        std::string result;
        result.reserve(prefix.size() + defaultDescription.size());
        result += prefix;
        result += defaultDescription;
        return result;
    }

    std::string ModuleProp::buildContent(Status status) {
        std::string content;
        content.reserve(256);
        content += "id=";
        content += module_prop_meta::kId;
        content += "\nname=";
        content += module_prop_meta::kName;
        content += "\nversion=";
        content += module_prop_meta::kVersion;
        content += "\nversionCode=";
        content += module_prop_meta::kVersionCode;
        content += "\nauthor=";
        content += module_prop_meta::kAuthor;
        content += "\ndescription=";
        content += descriptionFor(status);
        content += '\n';
        if (!module_prop_meta::kUpdateJson.empty()) {
            content += "updateJson=";
            content += module_prop_meta::kUpdateJson;
            content += '\n';
        }
        return content;
    }

    bool ModuleProp::syncInitialStatus() {
        std::lock_guard<std::mutex> lock(mutex_);
        Status target = Status::Default;
        if (hasUpdateFlag()) {
            target = Status::Updated;
        } else if (isScriptOnly()) {
            target = Status::ScriptOnly;
        }
        currentStatus_ = target;
        return writeFullAtomicallyLocked(buildContent(target));
    }

    bool ModuleProp::update(Status status) {
        std::lock_guard<std::mutex> lock(mutex_);
        const Status effective = hasUpdateFlag() ? Status::Updated : status;
        currentStatus_ = effective;
        return writeFullAtomicallyLocked(buildContent(effective));
    }

    bool ModuleProp::syncCurrentStatus() {
        std::lock_guard<std::mutex> lock(mutex_);
        if (hasUpdateFlag()) {
            currentStatus_ = Status::Updated;
            return writeFullAtomicallyLocked(buildContent(Status::Updated));
        }
        if (isScriptOnly()) {
            currentStatus_ = Status::ScriptOnly;
            return writeFullAtomicallyLocked(buildContent(Status::ScriptOnly));
        }
        if (currentStatus_ == Status::Updated || currentStatus_ == Status::ScriptOnly) {
            currentStatus_ = Status::Default;
        }
        if (currentStatus_ == Status::Default) {
            std::string existing;
            if (readFileString(propPath_, existing)) {
                if (existing == buildContent(Status::InjectSuccess)) {
                    currentStatus_ = Status::InjectSuccess;
                    return true;
                }
                if (existing == buildContent(Status::InjectFailure)) {
                    currentStatus_ = Status::InjectFailure;
                    return true;
                }
            }
        }
        return writeFullAtomicallyLocked(buildContent(currentStatus_));
    }

    bool ModuleProp::writeFullAtomicallyLocked(std::string_view content) const {
        std::string existing;
        if (readFileString(propPath_, existing) && existing == content) {
            return true;
        }

        char tmpSuffix[64];
        const auto pid = static_cast<long>(getpid());
        const auto tid = static_cast<long>(syscall(SYS_gettid));
        snprintf(tmpSuffix, sizeof(tmpSuffix), "/.module.prop.%ld.%ld.tmp", pid, tid);
        const std::string tmpPath = moduleDir_ + tmpSuffix;

        const int fd = open(tmpPath.c_str(), O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC | O_NOFOLLOW, 0644);
        if (fd < 0) {
            LOGE("[MOD-PROP] failed to create temp file %s: %s", tmpPath.c_str(), strerror(errno));
            return false;
        }

        (void) fchmod(fd, 0644);

        const bool written = writeAll(fd, content.data(), content.size());
        [[maybe_unused]] int savedErrno = written ? 0 : errno;
        const bool synced = written && fsyncRetry(fd);
        if (written && !synced) {
            savedErrno = errno;
        }
        const bool closed = (close(fd) == 0);
        if (synced && !closed) {
            savedErrno = errno;
        }

        if (!written || !synced || !closed) {
            LOGE("[MOD-PROP] failed to write temp file %s: %s", tmpPath.c_str(), strerror(savedErrno));
            unlink(tmpPath.c_str());
            return false;
        }

        if (rename(tmpPath.c_str(), propPath_.c_str()) != 0) {
            LOGE("[MOD-PROP] failed to replace %s: %s", propPath_.c_str(), strerror(errno));
            unlink(tmpPath.c_str());
            return false;
        }

        const int dirFd = open(moduleDir_.c_str(), O_RDONLY | O_DIRECTORY | O_CLOEXEC);
        if (dirFd >= 0) {
            (void) fsyncRetry(dirFd);
            close(dirFd);
        }

        return true;
    }

} // namespace pif
