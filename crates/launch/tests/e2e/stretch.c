/* Loaded into the namespace's bubblewrap alone, to hold open moments that last microseconds. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <unistd.h>

static pid_t monitor;
static int slow, deaf;

__attribute__((constructor)) static void start(void) {
  slow = getenv("STRETCH_SLOW") != NULL;
  deaf = getenv("STRETCH_DEAF") != NULL;
  monitor = getpid();
  /* Not for what bubblewrap runs. */
  unsetenv("STRETCH_SLOW");
  unsetenv("STRETCH_DEAF");
  unsetenv("LD_PRELOAD");
}

/* Slow: a second between asking to die with its parent and letting its child go on. */
ssize_t write(int fd, const void *from, size_t size) {
  static ssize_t (*real)(int, const void *, size_t);
  if (!real) real = dlsym(RTLD_NEXT, "write");
  if (slow && size == 8 && getpid() == monitor) {
    char name[64], to[64] = {0};
    snprintf(name, sizeof name, "/proc/self/fd/%d", fd);
    if (readlink(name, to, sizeof to - 1) > 0 && strstr(to, "eventfd")) {
      slow = 0;
      sleep(1);
    }
  }
  return real(fd, from, size);
}

/* Deaf: its parent's end goes unnoticed, as when the parent ends before it asks to be told. */
int prctl(int option, ...) {
  unsigned long arg[4];
  va_list rest;
  va_start(rest, option);
  for (int i = 0; i < 4; i++) arg[i] = va_arg(rest, unsigned long);
  va_end(rest);
  if (deaf && option == PR_SET_PDEATHSIG) return 0;
  return syscall(SYS_prctl, option, arg[0], arg[1], arg[2], arg[3]);
}
