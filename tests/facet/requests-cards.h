// A pretended graphics card for one side of the comparison of requests, and pictures on their way to the screen.
#pragma once

#include "moc_renderbackend.cpp"
#include "moc_presentationtime.cpp" // KWin compiles it by itself

namespace KWin
{

RenderDevice *RenderBackend::renderDevice() const { return nullptr; }
bool RenderBackend::testImportBuffer(GraphicsBuffer *, dev_t) { return false; }
FormatModifierMap RenderBackend::supportedFormats() const { return {}; }

struct TestCard : RenderBackend
{
    uint32_t takes = 0xff; // a bit for each of eight cards
    CompositingType compositingType() const override { return OpenGLCompositing; }
    QList<OutputLayer *> compatibleOutputLayers(BackendOutput *) override { return {}; }
    bool testImportBuffer(GraphicsBuffer *buffer, dev_t device) override
    {
        const DmaBufAttributes &it = *buffer->dmabufAttributes();
        std::string text = "card " + std::to_string(device) + " looks at " + std::to_string(it.width) + "x" + std::to_string(it.height) + " " + std::to_string(it.format) + " " + std::to_string(it.modifier) + ":";
        for (int i = 0; i < it.planeCount; ++i) {
            text += " " + std::to_string(it.offset[i]) + "+" + std::to_string(it.pitch[i]);
        }
        current->told += current->quiet ? "" : text + "\n";
        return takes >> device % 8 & 1;
    }
};

OutputFrame::OutputFrame(RenderLoop *, std::chrono::nanoseconds refreshDuration)
    : m_loop(nullptr), m_refreshDuration(refreshDuration), m_targetPageflipTime(), m_predictedRenderTime() { }
OutputFrame::~OutputFrame() = default;
std::chrono::nanoseconds OutputFrame::refreshDuration() const { return m_refreshDuration; }

// What the cards can show: each number stands for another list.
static QList<LinuxDmaBufV1Feedback::Tranche> tranches(uint32_t number, bool scanout)
{
    QList<LinuxDmaBufV1Feedback::Tranche> all;
    for (int i = number & 3; i >= 0; --i) {
        number /= 4;
        LinuxDmaBufV1Feedback::Tranche one{.device = dev_t(1 + number % 3), .flags = scanout ? LinuxDmaBufV1Feedback::TrancheFlag::Scanout : LinuxDmaBufV1Feedback::TrancheFlag::Sampling};
        // One after the other in maps, so that both sides go through them in the same order
        one.formatTable[number & 4 ? DRM_FORMAT_XRGB8888 : DRM_FORMAT_NV12].insert(number & 8 ? DRM_FORMAT_MOD_LINEAR : DRM_FORMAT_MOD_INVALID);
        if (number & 16) {
            one.formatTable[DRM_FORMAT_ARGB8888].insert(DRM_FORMAT_MOD_LINEAR);
        }
        all.append(one);
    }
    return all;
}

}
