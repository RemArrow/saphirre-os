// The other graphics cards of the comparison of requests, instead of the real core/gpumanager.h.
#pragma once
#include "core/graphicsbuffer.h"
#include <memory>
#include <sys/types.h>
#include <vector>

namespace KWin
{
struct RenderDevice
{
    dev_t number;
    dev_t deviceId() const { return number; }
};
struct GpuManager
{
    std::vector<std::unique_ptr<RenderDevice>> devices;
    const std::vector<std::unique_ptr<RenderDevice>> &renderDevices() const { return devices; }
    static inline std::unique_ptr<GpuManager> s_self;
    static GpuManager *self() { return s_self.get(); }
    std::optional<DmaBufAttributes> createUdmabuf(const ShmAttributes *) const { return {}; }
};
}
