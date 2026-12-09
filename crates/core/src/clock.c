/* The local time, which Rust's standard library does not give: the
 * offset from UTC of the local time, as the system's time zone says (on
 * the TV, /etc/localtime). time_t is 32 bits on the TV's glibc 2.28, so
 * the conversion stays in C; the offset comes back as long long, 64 bits
 * on every target, where long is 32 bits on the TV. Unix gives the offset
 * localtime_r applies (tm_gmtoff); Windows has neither, and the offset is
 * the local time read back as UTC (_mkgmtime) less the instant. */
#ifndef _WIN32
#define _DEFAULT_SOURCE
#endif
#include <time.h>

long long mana_utc_offset(long long seconds) {
    time_t at = (time_t)seconds;
    struct tm local;
#ifdef _WIN32
    if (localtime_s(&local, &at) != 0) {
        return 0;
    }
    return (long long)(_mkgmtime(&local) - at);
#else
    if (!localtime_r(&at, &local)) {
        return 0;
    }
    return local.tm_gmtoff;
#endif
}
