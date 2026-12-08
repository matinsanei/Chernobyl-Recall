#pragma once

// /Tests/TestHarness.hpp
// Lightweight, zero-dependency C++20 unit test assertion harness.

#include <cmath>
#include <cstdio>
#include <cstdlib>

namespace chernobyl::test {

struct TestCounters {
    int passed = 0;
    int failed = 0;
};

inline TestCounters& globalCounters() noexcept {
    static TestCounters c{};
    return c;
}

inline void reportFailure(const char* expr, const char* file, int line) noexcept {
    std::fprintf(stderr, "  [FAIL] %s:%d: %s\n", file, line, expr);
    ++globalCounters().failed;
}

inline void reportPass() noexcept {
    ++globalCounters().passed;
}

} // namespace chernobyl::test

#define CH_EXPECT_TRUE(cond) \
    do { \
        if (cond) { ::chernobyl::test::reportPass(); } \
        else { ::chernobyl::test::reportFailure(#cond, __FILE__, __LINE__); } \
    } while (0)

#define CH_EXPECT_FALSE(cond) CH_EXPECT_TRUE(!(cond))

#define CH_EXPECT_EQ(a, b) \
    do { \
        if ((a) == (b)) { ::chernobyl::test::reportPass(); } \
        else { ::chernobyl::test::reportFailure(#a " == " #b, __FILE__, __LINE__); } \
    } while (0)

#define CH_EXPECT_NEAR(a, b, eps) \
    do { \
        const double _va = static_cast<double>(a); \
        const double _vb = static_cast<double>(b); \
        if (std::abs(_va - _vb) <= static_cast<double>(eps)) { ::chernobyl::test::reportPass(); } \
        else { ::chernobyl::test::reportFailure(#a " ~= " #b, __FILE__, __LINE__); } \
    } while (0)

#define CH_TEST_SUMMARY(suiteName) \
    do { \
        const auto& _c = ::chernobyl::test::globalCounters(); \
        std::printf("[%s] Assertions passed=%d, failed=%d\n", (suiteName), _c.passed, _c.failed); \
        return (_c.failed == 0) ? 0 : 1; \
    } while (0)
