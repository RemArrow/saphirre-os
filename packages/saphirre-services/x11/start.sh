#!/bin/sh
# The compositor runs this when Xwayland starts, and waits for it before X11 programs see a window manager.
exec systemctl --user --no-block start saphirre-x11.service
