// What both of the comparisons with whole Wayland files need behind KWin's own files, once for each side.
#pragma once

namespace KWin
{

struct TestBuffer : GraphicsBuffer
{
    Buffer it;
    DmaBufAttributes attributes;
    wl_resource *resource = nullptr;
    QSize size() const override { return QSize(it.width, it.height); }
    bool hasAlphaChannel() const override { return it.alpha; }
    const DmaBufAttributes *dmabufAttributes() const override { return it.format ? &attributes : nullptr; }
    uint32_t format() const override { return it.format; }
    uint64_t modifier() const override { return 0; }
    uint32_t pitch() const override { return 0; }
};
static const struct wl_buffer_interface bufferRequests = {.destroy = [](wl_client *, wl_resource *resource) { wl_resource_destroy(resource); }};
// They only have to come out as what they are in the end. Where the real ones from the graphics card are asked first, they
// pass for the ones from shared memory.
#ifdef REAL_CARD_PICTURES
ShmClientBuffer *ShmClientBuffer::get(wl_resource *resource) { return static_cast<ShmClientBuffer *>(wl_resource_get_user_data(resource)); }
#else
LinuxDmaBufV1ClientBuffer *LinuxDmaBufV1ClientBuffer::get(wl_resource *resource) { return static_cast<LinuxDmaBufV1ClientBuffer *>(wl_resource_get_user_data(resource)); }
#endif

static std::string numberOf(double number) { return QByteArray::number(number, 'g', 17).toStdString(); }
static std::string numberOf(wl_resource *resource) { return resource ? std::to_string(wl_resource_get_id(resource)) : "none"; }

// What goes to a program, in words.
static std::string textOf(const wl_protocol_logger_message *message)
{
    std::string text = std::string(wl_resource_get_class(message->resource)) + " " + numberOf(message->resource) + ": " + message->message->name;
    const char *signature = message->message->signature;
    for (int i = 0; i < message->arguments_count; ++signature) {
        const wl_argument &value = message->arguments[i];
        switch (*signature) {
        case 'i': text += " " + std::to_string(value.i); break;
        case 'u': text += " " + std::to_string(value.u); break;
        case 'n': text += " new " + std::to_string(value.n); break;
        case 'f': text += " " + numberOf(wl_fixed_to_double(value.f)); break;
        case 's': text += std::string(" '") + (value.s ? value.s : "") + "'"; break;
        case 'o': text += " object " + (value.o ? std::to_string(wl_resource_get_id(reinterpret_cast<wl_resource *>(value.o))) : "none"); break;
        case 'a': text += " [" + QByteArray(static_cast<const char *>(value.a->data), value.a->size).toHex(' ').toStdString() + "]"; break;
        case 'h': text += " file"; break;
        default: continue;
        }
        ++i;
    }
    text += "\n";
    return text;
}

// A signal in words, or nothing if it isn't one of the compositor's.
static std::string textOf(QObject *from, int number, void **values, std::string (*nameOf)(QObject *object))
{
    if (!QByteArrayView(from->metaObject()->className()).startsWith("KWin::")) {
        return {};
    }
    const QMetaMethod method = QMetaObjectPrivate::signal(from->metaObject(), number);
    if (method.name() == "destroyed") {
        return {}; // by then it isn't clear any more who that was
    }
    std::string text = nameOf(from) + " says " + method.name().toStdString();
    for (int i = 0; i < method.parameterCount(); ++i) {
        QMetaType type = method.parameterMetaType(i);
        const void *value = values[i + 1];
        if (type.flags() & QMetaType::PointerToQObject) {
            text += " " + nameOf(*static_cast<QObject *const *>(value));
        } else if (type.hasRegisteredDebugStreamOperator()) {
            QString words;
            QDebug stream(&words);
            stream.nospace();
            type.debugStream(stream, value);
            text += " " + words.replace("Original::", "").replace("KWin::", "").toStdString();
        } else if (type.sizeOf() == 4) {
            text += " " + std::to_string(*static_cast<const int *>(value));
        } else {
            text += " a " + QByteArray(type.name()).split(':').last().toStdString();
        }
    }
    text += "\n";
    return text;
}

}
