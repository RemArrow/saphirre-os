// Only what the configuration of the screens needs from the rest of the compositor, instead of the real main.h.
#pragma once
#include "core/outputbackend.h"
#include "core/outputconfiguration.h"

namespace KWin
{
struct Application
{
    OutputBackend *screens = nullptr;
    OutputBackend *outputBackend() const { return screens; }
};
inline Application *kwinApp()
{
    static Application it;
    return &it;
}

struct Workspace
{
    std::expected<void, OutputError> applyOutputConfiguration(OutputConfiguration &config);
};
Workspace *workspace();
}
