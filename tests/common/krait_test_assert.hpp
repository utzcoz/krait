// SPDX-License-Identifier: GPL-3.0-only
#ifndef KRAIT_TEST_ASSERT_HPP
#define KRAIT_TEST_ASSERT_HPP

#include <cstdio>
#include <cstdlib>

/* Always-active test assertion so Release (-DNDEBUG) builds execute every check. */
#define KRAIT_CHECK(cond)                                                                                              \
    do {                                                                                                               \
        if (!(cond)) {                                                                                                 \
            std::fprintf(stderr, "KRAIT_CHECK failed: %s (%s:%d)\n", #cond, __FILE__, __LINE__);                       \
            std::abort();                                                                                              \
        }                                                                                                              \
    } while (0)

#endif // KRAIT_TEST_ASSERT_HPP
