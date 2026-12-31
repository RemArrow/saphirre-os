/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>

    SPDX-License-Identifier: GPL-2.0-or-later
*/
#pragma once

#include "core/backendoutput.h"

#include <QList>
#include <QPoint>
#include <QSize>
#include <memory>
#include <optional>

namespace KWin
{

enum class AccelerometerOrientation;
class OutputConfiguration;

namespace Facet
{
struct DisplayStore;
}

class KWIN_EXPORT OutputConfigurationStore
{
public:
    OutputConfigurationStore();
    ~OutputConfigurationStore();

    void clear();

    /**
     * Which of these outputs the user has switched on, before anything is on. Empty if nobody knows.
     */
    static QList<BackendOutput *> expectedOutputs(const QList<BackendOutput *> &outputs);

    enum class ConfigType {
        Preexisting,
        Generated,
    };
    std::optional<std::pair<OutputConfiguration, ConfigType>> queryConfig(const QList<BackendOutput *> &outputs, bool isLidClosed, AccelerometerOrientation orientation, bool isTabletMode);
    void storeConfig(const QList<BackendOutput *> &allOutputs, bool isLidClosed);
    /**
     * What gets stored from now on may not work. It's only saved with settle(true), and settle(false) forgets it.
     */
    void tryOut();
    void settle(bool hasWorked);

    void applyMirroring(OutputConfiguration &config, const QList<BackendOutput *> &outputs);
    bool isAutoRotateActive(const QList<BackendOutput *> &outputs, bool isTabletMode) const;
    bool isAutoBrightnessActive(const QList<BackendOutput *> &outputs) const;

private:
    void applyOrientationReading(OutputConfiguration &config, const QList<BackendOutput *> &outputs, AccelerometerOrientation orientation, bool isTabletMode);
    static void load(Facet::DisplayStore *store);
    void save();

    const std::unique_ptr<Facet::DisplayStore, void (*)(Facet::DisplayStore *)> m_store;
};

}
