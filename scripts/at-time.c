// at-time.sh loads this into the programs of a test. It adds a shift to the time of day that
// they ask the system for. The clock of the machine stays as it is, and so do waits, which
// count the time since the start of the machine.
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

#define SECOND 1000000000LL
// Nanoseconds, in a file that all programs of a run share. So the clock of PostgreSQL moves
// on while it runs.
static volatile long long *shift;

static int machine(clockid_t id, struct timespec *t) {
#ifdef __linux__
  return syscall(SYS_clock_gettime, id, t);
#else
  return clock_gettime(id, t);
#endif
}

static int moved_clock(clockid_t id, struct timespec *t) {
  int failed = machine(id, t), day = id == CLOCK_REALTIME;
#ifdef __linux__
  day |= id == CLOCK_REALTIME_COARSE;
#endif
  if (failed || !day || !shift) return failed;
  long long now = t->tv_sec * SECOND + t->tv_nsec + *shift;
  t->tv_sec = now / SECOND;
  t->tv_nsec = now % SECOND;
  return 0;
}

static int moved_day(struct timeval *tv, void *zone) {
  struct timespec t;
  (void)zone;
  if (moved_clock(CLOCK_REALTIME, &t)) return -1;
  if (tv) tv->tv_sec = t.tv_sec, tv->tv_usec = t.tv_nsec / 1000;
  return 0;
}

static time_t moved_time(time_t *to) {
  struct timespec t;
  if (moved_clock(CLOCK_REALTIME, &t)) return -1;
  if (to) *to = t.tv_sec;
  return t.tv_sec;
}

static void stop(const char *why) {
  fprintf(stderr, "at-time.c: %s\n", why);
  _exit(1);
}

// AT_TIME_FILE has the shift. AT_TIME_BEGINS is the second at which this program begins. The
// first one is PostgreSQL. After that the clock only goes forward, like any other.
__attribute__((constructor)) static void begin(void) {
  const char *file = getenv("AT_TIME_FILE"), *begins = getenv("AT_TIME_BEGINS");
  int fd = file ? open(file, O_RDWR) : -1;
  void *at = fd < 0 ? MAP_FAILED : mmap(0, sizeof *shift, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
  if (at == MAP_FAILED) stop("cannot open the file with the shift");
  close(fd);
  shift = at;
  if (!begins) return;
  struct timespec t;
  machine(CLOCK_REALTIME, &t);
  long long next = atoll(begins) * SECOND - (t.tv_sec * SECOND + t.tv_nsec);
  if (getenv("AT_TIME_TEST")) {
    if (!*shift) stop("the clock of PostgreSQL did not move");
    if (next < *shift) stop("the test was ready too late for this time, try again");
  }
  *shift = next;
  unsetenv("AT_TIME_BEGINS");
}

#ifdef __APPLE__
#define REPLACE(new, old) \
  __attribute__((used, section("__DATA,__interpose"))) static struct { \
    const void *n, *o; \
  } replace_##old = {(const void *)new, (const void *)old};
REPLACE(moved_clock, clock_gettime)
REPLACE(moved_day, gettimeofday)
REPLACE(moved_time, time)
#else
int clock_gettime(clockid_t id, struct timespec *t) { return moved_clock(id, t); }
int gettimeofday(struct timeval *restrict t, void *restrict zone) { return moved_day(t, zone); }
time_t time(time_t *to) { return moved_time(to); }
#endif
