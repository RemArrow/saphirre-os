// What the panel sees and what decorates windows, for one side of the comparison of requests.
#pragma once

namespace KWin
{

struct NamedIcon : QIconEngine
{
    explicit NamedIcon(const QString &name) : name(name) { }
    QString name;
    QString iconName() override { return name; }
    QIconEngine *clone() const override { return new NamedIcon(name); }
    void paint(QPainter *, const QRect &, QIcon::Mode, QIcon::State) override { }
};

void World::makeDesktop()
{
    const auto parent = display.get();
    tasks = new PlasmaWindowManagementInterface(parent, parent);
    starting = new PlasmaWindowActivationFeedbackInterface(parent, parent);
    desktops = new PlasmaVirtualDesktopManagementInterface(parent, parent);
    decorations = new ServerSideDecorationManagerInterface(parent, parent);
    palettes = new ServerSideDecorationPaletteManagerInterface(parent, parent);
    menus = new AppMenuManagerInterface(parent, parent);
    new SlideManagerInterface(parent, parent);
    new ShadowManagerInterface(parent, parent);
    new PlasmaShellInterface(parent, parent);
    recorder = new ScreencastV1Interface(parent, parent);
}

bool World::desktop(Act what, const double (&n)[6])
{
    const int a = n[2], b = n[3];
    const QString words = wordsFor(a), id = QStringLiteral("desk %1").arg(a % 4);
    switch (what) {
    case Task: {
        const auto all = tasks->windows();
        const auto task = all.isEmpty() ? nullptr : all[int(n[1]) % all.size()];
        if (n[0] < 2) {
            if (all.size() < 5) {
                tasks->createWindow(tasks, QUuid::createUuid());
            }
        } else if (task) {
            using Window = PlasmaWindowInterface;
            static constexpr void (Window::*states[])(bool) = {&Window::setActive, &Window::setMinimized, &Window::setMaximized, &Window::setFullscreen, &Window::setKeepAbove, &Window::setKeepBelow, &Window::setOnAllDesktops,
                &Window::setDemandsAttention, &Window::setCloseable, &Window::setMinimizeable, &Window::setMaximizeable, &Window::setFullscreenable, &Window::setSkipTaskbar, &Window::setSkipSwitcher, &Window::setShadeable,
                &Window::setShaded, &Window::setMovable, &Window::setResizable, &Window::setVirtualDesktopChangeable, &Window::setNoBorder, &Window::setCanSetNoBorder, &Window::setExcludeFromCapture};
            switch (int(n[0])) {
            case 2: delete task; break;
            case 3: task->setTitle(a % 7 ? words : QString(3000, QChar('x'))); break;
            case 4: task->setAppId(words); break;
            case 5: task->setPid(a); break;
            case 6: task->setResourceName(words); break;
            case 7: case 8: case 9: (task->*states[a % std::size(states)])(b & 1); break;
            case 10: task->setIcon(QIcon(new NamedIcon(words))); break;
            case 11: task->setParentWindow(b & 1 && all[a % all.size()] != task ? all[a % all.size()] : nullptr); break;
            case 12: task->setGeometry(Rect(a, b, n[4], n[5])); break;
            case 13: task->setClientGeometry(Rect(a, b, n[4], n[5])); break;
            case 14: b & 1 ? task->addPlasmaVirtualDesktop(id) : task->removePlasmaVirtualDesktop(id); break;
            case 15: b & 1 ? task->addPlasmaActivity(id) : task->removePlasmaActivity(id); break;
            case 16: task->setApplicationMenuPaths(words, wordsFor(b)); break;
            case 17:
                if (!task->d->mapped) {
                    task->map();
                }
                break;
            case 18: tasks->setShowingDesktopState(PlasmaWindowManagementInterface::ShowingDesktopState(b & 1)); break;
            case 19: {
                QList<quint32> numbers;
                QStringList names;
                for (int i = 0; i < b % 6; ++i) {
                    numbers.append(all[(a + i) % all.size()]->internalId()), names.append(all[(a + i) % all.size()]->uuid());
                }
                tasks->setStackingOrder(numbers), tasks->setStackingOrderUuids(names);
                break;
            }
            }
        }
        break;
    }
    case Desk: {
        const auto all = desktops->desktops();
        const auto desk = all.isEmpty() ? nullptr : all[int(n[1]) % all.size()];
        switch (int(n[0])) {
        case 0: desktops->createDesktop(id, b); break;
        case 1: desktops->removeDesktop(id); break;
        case 2: desktops->setRows(a % 4); break;
        case 3: desktops->setActiveDesktopForOutput(id, QStringLiteral("desk %1").arg(b % 4), wordsFor(b)); break;
        case 4: a % 2 ? void(startings.push_back(starting->createActivation(words))) : startings.clear(); break;
        case 5: decorations->setDefaultMode(ServerSideDecorationManagerInterface::Mode(a % 3)); break;
        case 6:
            for (const auto stream : recorder->findChildren<ScreencastStreamV1Interface *>()) {
                if (stream->d->resource() && b % 3 == 0) {
                    a % 4 < 1 ? stream->sendCreated(a) : a % 4 < 2 ? stream->sendFailed(words) : a % 4 < 3 ? stream->sendClosed() : stream->sendObjectSerial(0x100000002);
                }
            }
            break;
        case 7: case 8: case 9: case 10:
            if (desk) {
                n[0] < 8 ? desk->setName(words) : n[0] < 9 ? desk->setActive(b & 1) : n[0] < 10 ? desk->setPosition(a) : desk->sendDone();
            }
            break;
        }
        break;
    }
    case Decorate:
        if (const auto target = surface(n[0], n[1])) {
            if (const auto it = PlasmaShellSurfaceInterface::get(target)) {
                b & 1 ? it->hideAutoHidingPanel() : it->showAutoHidingPanel();
            }
            if (const auto it = ServerSideDecorationInterface::get(target)) {
                it->setMode(ServerSideDecorationManagerInterface::Mode(a % 3));
            }
        }
        break;
    default: return false;
    }
    return true;
}

std::string World::lookAtDesktop()
{
    std::string text;
    const auto numbers = [&](std::initializer_list<double> all) {
        for (const double number : all) {
            text += " " + numberOf(number);
        }
    };
    for (const auto task : tasks->windows()) {
        text += "task " + task->uuid().toStdString();
        std::map<std::string, Rect> places;
        for (const auto &[panel, place] : task->minimizedGeometries().asKeyValueRange()) {
            places[nameOf(panel)] = place;
        }
        for (const auto &[panel, place] : places) {
            text += " goes to " + panel, numbers({double(place.x()), double(place.y()), double(place.width()), double(place.height())});
        }
        text += "\n";
    }
    for (const auto desktop : desktops->desktops()) {
        text += desktop->id().toStdString() + " '" + desktop->name().toStdString() + "'", numbers({double(desktop->isActive()), double(desktop->position())}), text += "\n";
    }
    for (int i = 0; i < programs; ++i) {
        for (const Object &object : objects(i)) {
            const auto it = strcmp(object.kind, "wl_surface") ? nullptr : surface(i, object.id);
            const auto decoration = it ? ServerSideDecorationInterface::get(it) : nullptr;
            const auto palette = it ? palettes->paletteForSurface(it) : nullptr;
            const auto menu = it ? menus->appMenuForSurface(it) : nullptr;
            const auto slide = it ? it->slideOnShowHide() : nullptr;
            const auto shadow = it ? it->shadow() : nullptr;
            const auto shell = it ? PlasmaShellSurfaceInterface::get(it) : nullptr;
            const size_t before = text.size();
            if (decoration) {
                text += " decoration", numbers({double(int(decoration->mode())), double(int(decoration->preferredMode()))}), text += " of " + nameOf(decoration->surface());
            }
            if (palette) {
                text += " palette '" + palette->palette().toStdString() + "'";
            }
            if (menu) {
                text += " menu '" + menu->address().serviceName.toStdString() + "' '" + menu->address().objectPath.toStdString() + "'";
            }
            if (slide) {
                text += " slides", numbers({double(int(slide->location())), double(slide->offset())});
            }
            if (shadow) {
                text += " shadow", numbers({shadow->offset().left(), shadow->offset().top(), shadow->offset().right(), shadow->offset().bottom()});
                for (const auto part : {shadow->left(), shadow->topLeft(), shadow->top(), shadow->topRight(), shadow->right(), shadow->bottomRight(), shadow->bottom(), shadow->bottomLeft()}) {
                    text += " " + nameOf(part);
                }
            }
            if (shell) {
                text += " shell", numbers({double(shell->position().x()), double(shell->position().y()), double(int(shell->role())), double(shell->isPositionSet()), double(shell->wantsOpenUnderCursor()), double(int(shell->panelBehavior())),
                    double(shell->skipTaskbar()), double(shell->skipSwitcher()), double(shell->panelTakesFocus())});
            }
            if (text.size() > before) {
                text.insert(before, nameOf(it)), text += "\n";
            }
        }
    }
    return text;
}

}
