// Drives one side of the comparison: KWin's original recordings or ours. See cast.cpp.
#include "screencaststream.h"
#include "screencastsource.h"
#ifndef KWin
#include "facet/cast.h"
#endif

namespace KWin
{
struct RegionScreenCastSource
{
    Rect m_region;
    uint refreshRate() const;
};
#include AREA

struct Source : ScreenCastSource
{
    uint refreshRate() const override { return world.refresh; }
    quint32 drmFormat() const override { return world.format; }
    QSize textureSize() const override { return world.size; }
    qreal devicePixelRatio() const override { return world.scale; }
    void setRenderCursor(bool enable) override { did("draws the pointer", enable); }
    void setNextPresentationTimestamp(std::chrono::nanoseconds time, uint32_t rate) override { did("next", time.count(), rate); }
    Region render(GLFramebuffer *, const Region &repair) override { return draw("draw on the card", repair); }
    std::optional<Region> render(QImage *, const Region &repair) override
    {
        const Region changed = draw("draw in memory", repair);
        return roll(12) ? std::optional(changed) : std::nullopt;
    }
    void resume() override { did("resume"); }
    void pause() override { did("pause"); }
    bool includesCursor(Cursor *) const override { return world.pointerThere; }
    QPointF mapFromGlobal(const QPointF &point) const override { return point - world.origin; }
    RectF mapFromGlobal(const RectF &rect) const override { return rect.translated(-world.origin); }
    bool followsStreamSize() override { return world.follows; }
    void resize(const QSize &size) override { world.size = size, did("resize", size.width(), size.height()); }
    ~Source() override { did("source gone"); }

    Region draw(const char *what, const Region &repair)
    {
        did(what);
        if (!quiet) {
            for (const Rect &rect : repair.rects()) {
                did("repair", rect.left(), rect.top(), rect.right(), rect.bottom());
            }
        }
        if (!roll(12)) {
            Q_EMIT frame(); // something moves as it's drawn
        }
        if (!roll(12)) {
            world.size = {200 + roll(3), 100};
        }
        Region damage;
        for (int i = roll(4) ? roll(5) : 10 + roll(12); i > 0; --i) {
            damage |= Rect(roll(500), roll(500), 1 + roll(9), 1 + roll(9));
        }
        return damage;
    }
};

struct OneSide : Side
{
    std::shared_ptr<PipeWireCore> core;
    ScreenCastStream *stream = nullptr;
    Source *source = nullptr;
    bool closed = false;

    void begin(int mode) override
    {
        core = std::make_shared<PipeWireCore>();
        if (!world.core) {
            core->m_error = QStringLiteral("no core");
        }
        source = new Source;
        stream = new ScreenCastStream(source, core, nullptr);
        stream->setObjectName(QStringLiteral("name"));
        stream->setCursorMode(ScreencastV1Interface::CursorMode(mode));
        closed = false;
        QObject::connect(stream, &ScreenCastStream::closed, [this] {
            closed = true, did("closed");
        });
        QObject::connect(stream, &ScreenCastStream::ready, [](quint32 node, quint64 serial) {
            did("ready", node, serial);
        });
        const bool works = stream->init();
        did("init", works);
        did("error", stream->error());
        if (!works) {
            end();
        }
    }
    bool alive() override
    {
        if (stream && closed) {
            did("error", stream->error());
            end();
        }
        return stream;
    }
    void act(Deal deal, qint64 time) override
    {
        switch (deal) {
        case Deal::Vblank:
            if (std::exchange(world.armed, false)) {
                Q_EMIT VsyncSource::last->vblankOccurred(std::chrono::nanoseconds(time));
            }
            break;
        case Deal::Frame:
            Q_EMIT source->frame();
            break;
        case Deal::PointerMoved:
            Q_EMIT Cursors::self()->positionChanged();
            break;
        case Deal::PointerChanged:
            Q_EMIT Cursors::self()->currentCursorChanged();
            break;
        case Deal::SourceClosed:
            Q_EMIT source->closed();
            break;
        case Deal::CoreFailed:
            Q_EMIT core->pipewireFailed(QStringLiteral("failed"));
            break;
        case Deal::CardGone:
            Q_EMIT GpuManager::self()->renderDeviceRemoved(&theCard);
            break;
        case Deal::OtherCardGone:
            Q_EMIT GpuManager::self()->renderDeviceRemoved(&theOtherCard);
            break;
        case Deal::Close:
            stream->close();
            break;
        }
    }
    void end() override { delete std::exchange(stream, nullptr); }
    std::pair<uint, double> best(const QRect &area) override
    {
#ifdef KWin
        return {RegionScreenCastSource(Rect(area)).refreshRate(), devicePixelRatioForRegion(Rect(area))};
#else
        return {RegionScreenCastSource(Rect(area)).refreshRate(), bestScreens(Rect(area)).scale};
#endif
    }
};
}

std::unique_ptr<Side> MAKE_SIDE() { return std::make_unique<KWin::OneSide>(); }
