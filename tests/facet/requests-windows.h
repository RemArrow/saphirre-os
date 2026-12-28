// Windows, popups, what belongs to them, and pictures in shared memory, for one side of the comparison of requests.
#pragma once

namespace KWin
{

struct SessionStorage : XdgSessionStorageV1
{
    explicit SessionStorage(const QString &name) : XdgSessionStorageV1(name, 1 << 20) { }
};

void World::makeWindows()
{
    const auto parent = display.get();
    const auto shell = parent->findChild<XdgShellInterface *>();
    shell->setPingTimeoutInterval(std::chrono::hours(1));
    QObject::connect(shell, &XdgShellInterface::toplevelCreated, parent, [this](XdgToplevelInterface *it) { windows.push_back(it); });
    QObject::connect(shell, &XdgShellInterface::popupCreated, parent, [this](XdgPopupInterface *it) { popups.push_back(it); });
    QObject::connect(new XXPipShellV1Interface(parent, parent), &XXPipShellV1Interface::pipCreated, parent, [this](XXPipV1Interface *it) { pips.push_back(it); });
    new ShmClientBufferIntegration(parent);
    new SinglePixelBufferManagerV1(parent, parent);
    new XdgDecorationManagerV1Interface(parent, parent);
    new XdgToplevelIconManagerV1Interface(parent, parent);
    new XdgToplevelTagManagerV1(parent, parent);
    dialogs = new XdgDialogWmV1Interface(parent, parent);
    foreigners = new XdgForeignV2Interface(parent, parent);
    KSharedDataCache::deleteCache(QStringLiteral(NAME));
    new XdgSessionManagerV1Interface(parent, std::make_unique<SessionStorage>(QStringLiteral(NAME)), parent);
    const auto activation = new XdgActivationV1Interface(parent, parent);
    activation->setActivationTokenCreator([this](ClientConnection *client, SurfaceInterface *surface, uint serial, SeatInterface *seat, const QString &program) {
        told += quiet ? "" : nameOf(client) + " wants a token for " + nameOf(surface) + " " + std::to_string(serial) + " " + nameOf(seat) + " " + program.toStdString() + "\n";
        return serial % 3 ? QStringLiteral("token %1").arg(serial % 5) : QString();
    });
}

bool World::window(Act what, const double (&n)[6])
{
    std::erase_if(windows, [](const auto &it) { return !it || !it->surface(); });
    std::erase_if(popups, [](const auto &it) { return !it || !it->surface(); });
    std::erase_if(pips, [](const auto &it) { return !it || !it->surface(); });
    switch (what) {
    case Window: {
        const auto window = windows.empty() ? nullptr : windows[int(n[0]) % windows.size()].data();
        const auto popup = popups.empty() ? nullptr : popups[int(n[0]) % popups.size()].data();
        const QSizeF size(n[2], n[3]);
        if (window && n[1] < 8) {
            switch (int(n[1])) {
            case 0: case 1: case 2: window->sendConfigure(size, XdgToplevelInterface::States(int(n[4]))); break;
            case 3: window->sendConfigureBounds(size); break;
            case 4: window->sendWmCapabilities(XdgToplevelInterface::Capabilities(int(n[4]) & 15)); break;
            case 5: window->sendClose(); break;
            case 6: window->shell()->ping(window->xdgSurface()); break;
            case 7:
                if (const auto it = XdgToplevelDecorationV1Interface::get(window)) {
                    it->sendConfigure(XdgToplevelDecorationV1Interface::Mode(int(n[4]) % 4));
                }
                if (const auto session = window->session()) {
                    int(n[4]) & 4 ? session->write(QVariant(n[2])) : session->sendRestored();
                }
                break;
            }
        } else if (!pips.empty() && n[1] >= 13) {
            const auto pip = pips[int(n[0]) % pips.size()].data();
            n[1] == 13 ? void(pip->sendConfigureSize(size)) : n[1] == 14 ? pip->sendConfigureBounds(size) : pip->sendClosed();
        } else if (popup && n[1] >= 8) {
            switch (int(n[1])) {
            case 8: case 9: case 10: popup->sendConfigure(popup->positioner().placement(RectF(0, 0, n[2], n[3]))); break;
            case 11: popup->sendPopupDone(); break;
            case 12:
                if (popup->d->resource()->version() >= 3) {
                    popup->sendRepositioned(n[4]);
                }
                break;
            }
        }
        break;
    }
    case Shrink:
        if (ftruncate(pictureFile(0), n[0])) {
            abort();
        }
        break;
    case Picture:
        if (const auto it = surface(n[0], n[1]); it && it->buffer()) {
            const bool pretended = dynamic_cast<TestBuffer *>(it->buffer());
            const GraphicsBufferView view(it->buffer());
            uint32_t sum = 0;
            for (int y = 0; !view.isNull() && y < view.image()->height(); ++y) {
                const uchar *line = view.image()->constScanLine(y);
                for (qsizetype x = 0; x < view.image()->width() * view.image()->depth() / 8; ++x) {
                    sum = sum * 31 + line[x];
                }
            }
            told += quiet || pretended ? "" : "a picture of " + (view.isNull() ? "nothing" : std::to_string(view.image()->width()) + "x" + std::to_string(view.image()->height()) + " " + std::to_string(view.image()->format()) + " " + std::to_string(sum)) + "\n";
        }
        break;
    default: return false;
    }
    return true;
}

std::string World::lookAtWindows()
{
    std::string text;
    const auto numbers = [](std::initializer_list<double> all) {
        std::string text;
        for (const double number : all) {
            text += " " + numberOf(number);
        }
        return text;
    };
    std::erase_if(windows, [](const auto &it) { return !it || !it->surface(); });
    std::erase_if(popups, [](const auto &it) { return !it || !it->surface(); });
    const auto geometry = [&](const XdgSurfaceInterface *it) {
        const RectF at = it->windowGeometry();
        return numbers({at.left(), at.top(), at.right(), at.bottom(), double(it->isConfigured())});
    };
    for (const auto &it : windows) {
        text += nameOf(it) + " '" + it->title().toStdString() + "' '" + it->appId().toStdString() + "' '" + it->tag().toStdString() + "' '" + it->description().toStdString() + "'"
            + numbers({it->minimumSize().width(), it->minimumSize().height(), it->maximumSize().width(), it->maximumSize().height()}) + " in" + geometry(it->xdgSurface()) + " above " + nameOf(it->parentXdgToplevel())
            + " for " + nameOf(foreigners->transientFor(it->surface())) + " icon";
        for (const QSize &size : it->customIcon().availableSizes()) {
            text += numbers({double(size.width())});
        }
        if (const auto decoration = XdgToplevelDecorationV1Interface::get(it)) {
            text += " decorated" + numbers({double(int(decoration->preferredMode()))});
        }
        if (const auto dialog = dialogs->dialogForToplevel(it)) {
            text += " dialog" + numbers({double(dialog->isModal())}) + " of " + nameOf(dialog->toplevel());
        }
        if (const auto session = it->session()) {
            text += " session " + session->toplevelId().toStdString() + numbers({double(session->exists()), session->read().toDouble()});
        }
        text += "\n";
    }
    for (const auto &it : popups) {
        const XdgPositioner &how = it->positioner();
        text += nameOf(it) + " in" + geometry(it->xdgSurface()) + " above " + nameOf(it->parentSurface());
        for (const RectF &bounds : {RectF(0, 0, 200, 150), RectF(-300, 20, 90, 2000)}) {
            const RectF at = how.placement(bounds);
            text += numbers({at.left(), at.top(), at.right(), at.bottom()});
        }
        text += numbers({how.size().width(), how.size().height(), double(how.isReactive())}) + "\n";
    }
    std::erase_if(pips, [](const auto &it) { return !it || !it->surface(); });
    for (const auto &it : pips) {
        text += nameOf(it) + " '" + it->applicationId().toStdString() + "' in" + geometry(it->xdgSurface()) + "\n";
    }
    return text;
}

}
