// Signals without moc, for made-up parts of Qt and KWin.
#pragma once
#include <QString>

#include <any>
#include <functional>
#include <string>
#include <vector>

namespace KWin
{

struct Thing
{
    struct Listener
    {
        std::string signal;
        std::any call;
    };
    std::vector<Listener> listeners;
    QString name;

    explicit Thing(Thing * = nullptr) { }
    virtual ~Thing() = default;
    void setObjectName(const QString &name) { this->name = name; }
    QString objectName() const { return name; }

    static std::string nameOf(auto signal) { return std::string(reinterpret_cast<const char *>(&signal), sizeof(signal)); }
    template<typename T, typename... A> void tell(void (T::*signal)(A...), const std::type_identity_t<A> &...values)
    {
        const auto all = listeners;
        for (const auto &[name, call] : all) {
            if (name == nameOf(signal)) {
                std::any_cast<const std::function<void(A...)> &>(call)(values...);
            }
        }
    }
    template<typename T, typename... A, typename Self, typename What> static void connect(auto *sender, void (T::*signal)(A...), Self *self, What what)
    {
        std::function<void(A...)> call = [self, what](A... values) {
            if constexpr (std::is_invocable_v<What, Self *, A...>) {
                std::invoke(what, self, values...);
            } else if constexpr (std::is_invocable_v<What, Self *>) {
                std::invoke(what, self);
            } else if constexpr (std::is_invocable_v<What, A...>) {
                what(values...);
            } else {
                what();
            }
        };
        sender->listeners.push_back({nameOf(signal), call});
    }
};

}
