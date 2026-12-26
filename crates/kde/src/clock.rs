// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Wait until a time of day, or until somebody sets the clock. Waking the computer up counts as setting it.
use anyhow::Result;
use async_io::Async;
use rustix::io::Errno;
use rustix::time::{ClockId, Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec, clock_gettime, timerfd_create, timerfd_settime};
use std::os::fd::OwnedFd;
use std::time::Duration;

pub struct Clock(Async<OwnedFd>);

impl Clock {
    pub fn new() -> Result<Self> {
        Ok(Self(Async::new(timerfd_create(TimerfdClockId::Realtime, TimerfdFlags::CLOEXEC | TimerfdFlags::NONBLOCK)?)?))
    }

    /// Ends after `time` (in whole seconds), or earlier when the clock was set. Says whether it was.
    pub async fn sleep(&self, time: Duration) -> Result<bool> {
        // The timer's own clock. Tests show the program another one.
        let now = clock_gettime(ClockId::Realtime);
        let until = Timespec { tv_sec: now.tv_sec.saturating_add_unsigned(time.as_secs()), ..now };
        let when = Itimerspec { it_interval: Timespec { tv_sec: 0, tv_nsec: 0 }, it_value: until };
        let flags = TimerfdTimerFlags::ABSTIME | TimerfdTimerFlags::CANCEL_ON_SET;
        match timerfd_settime(&self.0, flags, &when) {
            Ok(_) => {}
            // The clock was set since the last time.
            Err(Errno::CANCELED) => return Ok(true),
            Err(e) => return Err(e.into()),
        }
        Ok(self.0.read_with(|fd| match rustix::io::read(fd, &mut [0u8; 8]) {
            Ok(_) => Ok(false),
            Err(Errno::CANCELED) => Ok(true),
            Err(e) => Err(e.into()),
        }).await?)
    }
}
