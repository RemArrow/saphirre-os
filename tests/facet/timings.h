// Whether a display can show a mode with these timings, without the code that this is compared with
#pragma once
#include <cstdint>

static constexpr auto isReal = [](const auto &mode) {
    if (!mode.hdisplay || !mode.vdisplay || mode.hdisplay > mode.htotal || mode.vdisplay > mode.vtotal) {
        return false;
    }
    // as KWin counts, in thousandths of a Hertz, but with enough bits
    uint64_t rate = (uint64_t(mode.clock) * 1'000'000 / mode.htotal + mode.vtotal / 2) / mode.vtotal;
    rate = mode.flags & 1 << 4 ? rate * 2 : rate; // interlaced
    rate = mode.flags & 1 << 5 ? rate / 2 : rate; // every line twice
    rate = mode.vscan > 1 ? rate / mode.vscan : rate;
    return rate >= 2 && rate <= INT32_MAX;
};
