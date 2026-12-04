// A throwaway sampling profiler for the running app (perf_event is off on this machine): LD_PRELOAD it, SIGPROF samples the main thread's
// stack, the addresses go to $SAMP_OUT when the process ends, and resolve.py turns them into function names with addr2line.
#define _GNU_SOURCE
#include <execinfo.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/time.h>
#include <unistd.h>
#include <sys/syscall.h>
#include <pthread.h>
#include <time.h>
#define MAXS 200000
#define DEPTH 40
static void *stacks[MAXS][DEPTH];
static int depths[MAXS];
static volatile int n = 0;
static pid_t main_tid;
static void handler(int sig) {
    if (syscall(SYS_gettid) != main_tid) return;
    int i = n;
    if (i >= MAXS) return;
    depths[i] = backtrace(stacks[i], DEPTH);
    n = i + 1;
}
static void term(int sig) { exit(0); }
__attribute__((constructor)) static void start(void) {
    signal(SIGTERM, term);
    main_tid = syscall(SYS_gettid);
    struct sigaction sa; memset(&sa, 0, sizeof sa);
    sa.sa_handler = handler; sa.sa_flags = SA_RESTART;
    sigaction(SIGPROF, &sa, NULL);
    int hz = getenv("SAMP_HZ") ? atoi(getenv("SAMP_HZ")) : 500;
    // A timer on the main thread's own CPU time, delivered to it alone.
    struct sigevent ev; memset(&ev, 0, sizeof ev);
    ev.sigev_notify = SIGEV_THREAD_ID; ev.sigev_signo = SIGPROF; ev._sigev_un._tid = main_tid;
    timer_t t; if (timer_create(CLOCK_THREAD_CPUTIME_ID, &ev, &t) == 0) {
        struct itimerspec its = {{0, 1000000000L / hz}, {0, 1000000000L / hz}};
        timer_settime(t, 0, &its, NULL);
    }
}
static void dump(void) {
    const char *out = getenv("SAMP_OUT"); if (!out) return;
    FILE *f = fopen(out, "w"); if (!f) return;
    FILE *m = fopen("/proc/self/maps", "r"); char line[512];
    while (m && fgets(line, sizeof line, m)) if (!strstr(line, "libsamp") && (strstr(line, "/frameling") || strstr(line, "prof-run") || strstr(line, "engine-perf"))) { fputs("MAP ", f); fputs(line, f); }
    if (m) fclose(m);
    for (int i = 0; i < n; i++) { fputs("S", f); for (int d = 0; d < depths[i]; d++) fprintf(f, " %p", stacks[i][d]); fputc('\n', f); }
    fclose(f);
}
__attribute__((destructor)) static void finish(void) { signal(SIGPROF, SIG_IGN); dump(); }
