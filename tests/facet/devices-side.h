// Drives one side of the comparison: KWin's original code for input devices or ours. See devices.cpp.
#include "devices.h"
#include "devices-world.h"
#include <KConfigGroup>
#include <KSharedConfig>
#include <QMutexLocker>
#include <deque>
#include <ranges>
#define private public
#include SIDE_CONNECTION
#include SIDE_CONTEXT
#include SIDE_DEVICE
#include SIDE_EVENTS
#undef private
#include "devices-session.h"

namespace KWin
{
namespace LibInput
{
Context::Context(Session *session, std::unique_ptr<Udev> &&udev) : m_session(session), m_libinput(reinterpret_cast<libinput *>(this)), m_suspended(false), m_udev(std::move(udev)) {}
Context::~Context() = default;
bool Context::initialize() { return true; }
Session *Context::session() const { return m_session; }
int Context::fileDescriptor() { return -1; }
void Context::dispatch() { did("dispatch"); }
void Context::suspend() { m_suspended = true, did("suspend"); }
void Context::resume() { m_suspended = refusals > 0 && refusals--, did("resume"); }
std::unique_ptr<Event> Context::event()
{
    return Event::create(std::exchange(theQueue, nullptr));
}
}

// Hears every signal of a device, with what it carries and what the device and the settings file say at that moment.
struct Spy : QObject
{
    LibInput::Device *device;
    std::vector<QMetaMethod> signals_;
    std::vector<std::vector<QMetaProperty>> properties;
    Spy(LibInput::Device *device) : QObject(device), device(device)
    {
        const QMetaObject *meta = device->metaObject();
        for (int i = QObject::staticMetaObject.methodCount(); i < meta->methodCount(); ++i) {
            if (meta->method(i).methodType() == QMetaMethod::Signal) {
                QMetaObject::connect(device, i, this, QObject::staticMetaObject.methodCount() + int(signals_.size()), Qt::DirectConnection);
                signals_.push_back(meta->method(i));
                properties.emplace_back();
                for (int p = 0; p < meta->propertyCount(); ++p) {
                    if (meta->property(p).notifySignalIndex() == i) {
                        properties.back().push_back(meta->property(p));
                    }
                }
            }
        }
    }
    int qt_metacall(QMetaObject::Call call, int id, void **arguments) override
    {
        id = QObject::qt_metacall(call, id, arguments);
        if (id < 0 || call != QMetaObject::InvokeMetaMethod || quiet) {
            return id;
        }
        Deed deed{std::string_view(signals_[id].name().constData())};
        size_t at = 0;
        for (int i = 0; i < signals_[id].parameterCount(); ++i) {
            const QMetaType type = signals_[id].parameterMetaType(i);
            const void *from = arguments[i + 1];
            if (type.flags() & QMetaType::IsPointer || type.name()[strlen(type.name()) - 1] == '*') {
                void *pointer = *static_cast<void *const *>(from);
                deed.numbers[at++] = !pointer ? 0 : pointer == device ? 1 : quint64(static_cast<LibInput::TabletTool *>(pointer)->handle());
            } else if (type == QMetaType::fromType<QPointF>()) {
                deed.numbers[at++] = number(static_cast<const QPointF *>(from)->x()), deed.numbers[at++] = number(static_cast<const QPointF *>(from)->y());
            } else if (type == QMetaType::fromType<double>()) {
                deed.numbers[at++] = number(*static_cast<const double *>(from));
            } else {
                memcpy(&deed.numbers[at++], from, std::min<size_t>(8, type.sizeOf()));
            }
        }
        for (const QMetaProperty &property : properties[id]) {
            deed.text += property.read(device).toString() + u' ';
        }
        if (!properties[id].empty()) {
            const auto file = device->m_config.isValid() ? device->m_config.entryMap() : QMap<QString, QString>();
            for (const auto &[key, value] : file.asKeyValueRange()) {
                deed.text += key + u'=' + value + u' ';
            }
        }
        deeds.push_back(deed);
        return -1;
    }
};

struct Driver : ::Side
{
    std::unique_ptr<LibInput::Connection> connection;
    KSharedConfigPtr config;
    std::vector<QPointer<LibInput::Device>> devices;
    Session session;

    void fill(const Settings &settings)
    {
        for (const auto &[path, key, value] : settings) {
            KConfigGroup group = config->group(path[0]);
            for (const QString &name : path | std::views::drop(1)) {
                group = group.group(name);
            }
            group.writeEntry(key, value);
        }
    }
    void begin(const Settings &settings) override
    {
        theWorkspace.plug();
        config = KSharedConfig::openConfig(QString(), KConfig::SimpleConfig);
        fill(settings);
        connection.reset(new LibInput::Connection(std::make_unique<LibInput::Context>(&session, std::make_unique<Udev>())));
        connection->setInputConfig(config);
        QObject::connect(connection.get(), &LibInput::Connection::deviceAdded, connection.get(), [this](LibInput::Device *device) {
            did("added");
            devices.push_back(device);
            if (!quiet) {
                new Spy(device);
            }
        });
        QObject::connect(connection.get(), &LibInput::Connection::deviceRemoved, connection.get(), [](LibInput::Device *device) {
            did("removed", device->vendor());
        });
    }
    void event(libinput_event *event) override
    {
        connection->m_eventQueue.push_back(LibInput::Event::create(event));
    }
    void process() override { connection->processEvents(); }
    void screens() override
    {
        theWorkspace.plug();
        connection->updateScreens();
    }
    void globalChange(int type, int arg, const Settings &settings) override
    {
        fill(settings);
        connection->slotKGlobalSettingsNotifyChange(type, arg);
    }
    void suspend(bool twice) override
    {
        connection->deactivate();
        if (twice) {
            connection->deactivate();
        }
        connection->m_input->resume();
    }
    bool comeBack(int milliseconds) override
    {
        connection->doSetup();
        Q_EMIT session.activeChanged(false);
        Q_EMIT session.activeChanged(true);
        for (QDeadlineTimer end(milliseconds); connection->m_input->isSuspended() && !end.hasExpired();) {
            QCoreApplication::processEvents(QEventLoop::AllEvents, 50);
            QThread::msleep(5);
        }
        return !connection->m_input->isSuspended();
    }
    void set(int device, int property, const QVariant &value) override
    {
        if (LibInput::Device *it = devices[device]) {
            QMetaProperty at = it->metaObject()->property(property);
            if (at.isWritable()) {
                at.write(it, value);
            }
        }
    }
    void setUuid(int device, const QString &uuid) override
    {
        if (LibInput::Device *it = devices[device]) {
            it->setOutputUuid(uuid);
        }
    }
    void setLeds(int device, uint leds) override
    {
        if (LibInput::Device *it = devices[device]) {
            it->setLeds(LEDs::fromInt(leds));
        }
    }
    QMetaObject const *meta() const override { return &LibInput::Device::staticMetaObject; }
    std::vector<QVariant> look(int device) override
    {
        std::vector<QVariant> all;
        LibInput::Device *it = devices[device];
        if (!it) {
            return all;
        }
        for (int i = 0; i < it->metaObject()->propertyCount(); ++i) {
            all.push_back(it->metaObject()->property(i).read(it));
            if (all.back().metaType().flags() & QMetaType::IsEnumeration) {
                all.back() = all.back().toInt();
            }
        }
        all.push_back(it->outputUuid());
        all.push_back(it->sysPath());
        all.push_back(it->busType());
        all.push_back(it->leds().toInt());
        all.push_back(it->output() ? it->output()->uuid() + it->output()->name() : QStringLiteral("none"));
        QString groups;
        for (const auto &group : it->modeGroups()) {
            QDebug(&groups) << group.modeCount << group.buttons << group.rings << group.strips << group.dials;
        }
        all.push_back(groups);
        all.push_back(connection->devicesSysNames() + connection->ListPointers() + connection->ListKeyboards() + connection->ListTouch());
        for (const LibInput::TabletTool *tool : std::as_const(connection->m_tools)) {
            all.push_back(int(tool->type()) * 100 + tool->capabilities().size());
        }
        return all;
    }
    QString file() const override
    {
        QString all;
        const std::function<void(const KConfigGroup &)> read = [&](const KConfigGroup &group) {
            const auto entries = group.entryMap();
            for (const auto &[key, value] : entries.asKeyValueRange()) {
                all += group.name() + u'/' + key + u'=' + value + u'\n';
            }
            for (const QString &name : group.groupList()) {
                read(group.group(name));
            }
        };
        read(config->group(QStringLiteral("Libinput")));
        return all;
    }
    void end() override
    {
        devices.clear();
        connection.reset();
        // Devices that were unplugged still hold the settings, and the next round would get the same ones
        QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
        config.reset();
    }
};

}

std::unique_ptr<Side> MAKE_SIDE() { return std::make_unique<KWin::Driver>(); }
