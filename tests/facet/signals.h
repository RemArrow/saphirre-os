// Signals and slots for classes that only pretend to be Qt's: connect, disconnect and send work without moc.
#pragma once
#include <algorithm>
#include <any>
#include <functional>
#include <string>
#include <type_traits>
#include <vector>

template<typename Signal>
std::string nameOf(Signal signal) { return std::string(reinterpret_cast<const char *>(&signal), sizeof signal); }

struct Sender
{
    struct Connection
    {
        std::string signal;
        const void *to;
        std::any call;
    };
    std::vector<Connection> connections;

    virtual ~Sender() = default;
    template<typename Signal>
    int listeners(Signal signal) const
    {
        return std::ranges::count(connections, nameOf(signal), &Connection::signal);
    }

    template<typename From, typename Class, typename... Values, typename To, typename Call>
    static void connect(From *from, void (Class::*signal)(Values...), To *to, Call call)
    {
        std::function<void(Values...)> slot = [to, call](Values... values) {
            if constexpr (std::is_invocable_v<Call, To *, Values...>) {
                std::invoke(call, to, values...);
            } else if constexpr (std::is_member_function_pointer_v<Call>) {
                std::invoke(call, to);
            } else if constexpr (std::is_invocable_v<Call, Values...>) {
                call(values...);
            } else {
                call();
            }
        };
        from->connections.push_back({nameOf(signal), to, slot});
    }
    template<typename From, typename Class, typename... Values, typename To, typename Call>
    static void disconnect(From *from, void (Class::*signal)(Values...), To *to, Call)
    {
        std::erase_if(from->connections, [&](const Connection &c) { return c.signal == nameOf(signal) && c.to == to; });
    }
};

template<typename From, typename Class, typename... Values>
void send(From *from, void (Class::*signal)(Values...), const std::type_identity_t<std::remove_cvref_t<Values>> &...values)
{
    // Whoever listens may change the list, or delete the sender.
    for (const auto all = from->connections; const auto &c : all) {
        if (c.signal == nameOf(signal)) {
            std::any_cast<std::function<void(Values...)>>(c.call)(values...);
        }
    }
}
