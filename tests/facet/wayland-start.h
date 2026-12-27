// What both sides of the Wayland comparison start with. Private parts are open, to look at what comes out.
#pragma once
#include "wayland.h"

#include <epoxy/gl.h>
#include <QtCore>
#include <QtGui>
#include <QtCore/private/qmetaobject_p.h>
#include <QtCore/private/qobject_p.h>
#include <QtQml>
#include <wayland-server.h>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <deque>
#include <expected>
#include <fcntl.h>
#include <linux/input.h>
#include <functional>
#include <map>
#include <memory>
#include <optional>
#include <poll.h>
#include <ranges>
#include <set>
#include <span>
#include <sstream>
#include <sys/socket.h>
#include <systemd/sd-login.h>
#include <thread>
#include <unordered_map>
#include <variant>
#include <vector>
#include <xf86drm.h>
#define private public
#define protected public
