/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2015 Martin Gräßlin <mgraesslin@kde.org>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#pragma once
#include "core/outputbackend.h"

#include <QHash>
#include <QList>
#include <QPointer>
#include <QSize>
#include <QSocketNotifier>

#include <memory>
#include <sys/types.h>

namespace KWin
{

class Session;
class Udev;
class UdevMonitor;
class UdevDevice;

class Cursor;
class DrmAuthHandle;
class DrmGpu;
class DrmVirtualOutput;
class DrmRenderBackend;
class OutputChangeSet;

class KWIN_EXPORT DrmBackend : public OutputBackend
{
    Q_OBJECT

public:
    explicit DrmBackend(Session *session, QObject *parent = nullptr);
    ~DrmBackend() override;

    std::unique_ptr<InputBackend> createInputBackend() override;
    std::unique_ptr<EglBackend> createOpenGLBackend(RenderDevice *device) override;

    bool initialize() override;

    QList<BackendOutput *> outputs() const override;
    Session *session() const override;

    QList<CompositingType> supportedCompositors() const override;

    QString supportInformation() const override;
    BackendOutput *createVirtualOutput(const QString &name, const QString &description, const QSize &size, double scale) override;
    void removeVirtualOutput(BackendOutput *output) override;

    DrmGpu *findGpu(dev_t deviceId) const;
    size_t gpuCount() const;

    void setRenderBackend(DrmRenderBackend *backend);
    DrmRenderBackend *renderBackend() const;

    void createLayers();
    void releaseBuffers();
    void updateOutputs(DrmGpu *onlyUpdate = nullptr);

    const std::vector<std::unique_ptr<DrmGpu>> &gpus() const;

    /**
     * Whether nobody knows yet if the last configuration works. The driver has accepted it in a test, but it can still refuse
     * the modeset.
     */
    bool isOnTrial() const;

Q_SIGNALS:
    void gpuAdded(DrmGpu *gpu);
    void gpuRemoved(DrmGpu *gpu);
    /**
     * The configuration that was on trial is on the screens
     */
    void configurationWorked();
    /**
     * The driver has refused the one on trial after all, and the outputs have the last one again that worked
     */
    void configurationRefused();

protected:
    std::expected<void, OutputError> applyOutputChanges(const OutputConfiguration &config) override;

private:
    friend class DrmGpu;
    void addOutput(BackendOutput *output);
    void removeOutput(BackendOutput *output);
    void handleUdevEvent();
    DrmGpu *addGpu(const QString &fileName);
    std::expected<void, OutputError> changeOutputs(const OutputConfiguration &config);
    bool hasWorked() const;
    void checkTrial();
    void goBack();

    std::unique_ptr<Udev> m_udev;
    std::unique_ptr<UdevMonitor> m_udevMonitor;
    std::unique_ptr<QSocketNotifier> m_socketNotifier;
    Session *m_session;
    QList<BackendOutput *> m_outputs;

    QStringList m_explicitGpus;
    QHash<QString, std::shared_ptr<DrmAuthHandle>> m_gpuAuthHandles;
    std::vector<std::unique_ptr<DrmGpu>> m_gpus;
    QList<DrmVirtualOutput *> m_virtualOutputs;
    DrmRenderBackend *m_renderBackend = nullptr;
    QHash<BackendOutput *, std::shared_ptr<OutputChangeSet>> m_working; // the settings from before the trial
    bool m_isOnTrial = false;
    bool m_isBack = false; // at those, but they don't work anymore either if this gets refused, too
};

}
