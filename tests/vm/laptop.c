/* What virtual machines lack, for sleep_test.py: a lid, which SIGUSR1 closes and SIGUSR2 opens, and a lamp behind the
   screen. Both are there as long as this runs. */
#include <fcntl.h>
#include <linux/uinput.h>
#include <linux/uleds.h>
#include <signal.h>
#include <string.h>
#include <sys/ioctl.h>
#include <unistd.h>

int main(void) {
  struct uinput_setup setup = {.id = {.bustype = BUS_HOST, .vendor = 1, .product = 5}};
  strcpy(setup.name, "Lid Switch");
  int fd = open("/dev/uinput", O_WRONLY);
  if (fd < 0 || ioctl(fd, UI_SET_EVBIT, EV_SW) || ioctl(fd, UI_SET_SWBIT, SW_LID) || ioctl(fd, UI_DEV_SETUP, &setup) || ioctl(fd, UI_DEV_CREATE))
    return 1;
  struct uleds_user_dev lamp = {.name = "lcd-backlight", .max_brightness = 200};
  int light = open("/dev/uleds", O_RDWR);
  if (light < 0 || write(light, &lamp, sizeof lamp) != sizeof lamp)
    return 3;
  sigset_t signals;
  sigemptyset(&signals);
  sigaddset(&signals, SIGUSR1);
  sigaddset(&signals, SIGUSR2);
  sigprocmask(SIG_BLOCK, &signals, NULL);
  for (int got; !sigwait(&signals, &got);) {
    struct input_event events[2] = {{.type = EV_SW, .code = SW_LID, .value = got == SIGUSR1}, {.type = EV_SYN, .code = SYN_REPORT}};
    if (write(fd, events, sizeof events) != sizeof events)
      return 2;
  }
}
