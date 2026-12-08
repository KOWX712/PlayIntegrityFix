#pragma once

#include "module_prop_meta.hpp"

#include <mutex>
#include <string>
#include <string_view>

namespace pif {

    class ModuleProp {
    public:
        enum class Status {
            Default,
            ScriptOnly,
            InjectSuccess,
            InjectFailure,
            Updated,
        };

        static constexpr std::string_view defaultDescription        = module_prop_meta::kDefaultDescription;
        static constexpr std::string_view scriptOnlyDescription     = "[⏹ Script-only mode enabled, not injecting] ";
        static constexpr std::string_view injectSuccessDescription  = "[✅ Working, module is loaded] ";
        static constexpr std::string_view failureDescription        = "[❌ Injection failed, check logs for details] ";
        static constexpr std::string_view updateDescription         = "[🔄 Module is updated, reboot to take effect] ";

        ModuleProp(std::string moduleDir, std::string scriptOnlyFlag);

        bool syncInitialStatus();

        bool update(Status status);

        bool syncCurrentStatus();

        [[nodiscard]] bool hasUpdateFlag() const;

        [[nodiscard]] bool isScriptOnly() const;

        [[nodiscard]] static std::string descriptionFor(Status status);

        [[nodiscard]] static std::string buildContent(Status status);

    private:
        bool writeFullAtomicallyLocked(std::string_view content) const;

        std::string moduleDir_;
        std::string propPath_;
        std::string updateFlagPath_;
        std::string scriptOnlyFlagPath_;
        mutable std::mutex mutex_;
        Status currentStatus_ = Status::Default;
    };

} // namespace pif
