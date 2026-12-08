#pragma once

#include <array>
#include <atomic>
#include <cstddef>

namespace chernobyl::client {

#if defined(_MSC_VER)
// The head/tail cache-line separation is intentional (false-sharing avoidance);
// MSVC reports the resulting tail padding as C4324 under /W4.
#pragma warning(push)
#pragma warning(disable : 4324)
#endif

/// Cache-line-aligned, wait-free Single-Producer / Single-Consumer (SPSC) ring buffer.
/// Used to pass packets safely between the ENet network thread and Unreal Game Thread
/// with zero dynamic heap allocations, zero mutex contention, and zero false sharing.
template <typename T, std::size_t Capacity>
class LockFreeRingBuffer {
    static_assert((Capacity & (Capacity - 1)) == 0, "Capacity must be a power of 2");

public:
    [[nodiscard]] bool push(const T& item) noexcept {
        const std::size_t head = head_.load(std::memory_order_relaxed);
        const std::size_t next = (head + 1) & (Capacity - 1);
        if (next == tail_.load(std::memory_order_acquire)) {
            return false; // Full
        }
        buffer_[head] = item;
        head_.store(next, std::memory_order_release);
        return true;
    }

    [[nodiscard]] bool pop(T& outItem) noexcept {
        const std::size_t tail = tail_.load(std::memory_order_relaxed);
        if (tail == head_.load(std::memory_order_acquire)) {
            return false; // Empty
        }
        outItem = buffer_[tail];
        tail_.store((tail + 1) & (Capacity - 1), std::memory_order_release);
        return true;
    }

    [[nodiscard]] bool empty() const noexcept {
        return tail_.load(std::memory_order_acquire) == head_.load(std::memory_order_acquire);
    }

private:
    alignas(64) std::atomic<std::size_t> head_{0};
    alignas(64) std::atomic<std::size_t> tail_{0};
    alignas(64) std::array<T, Capacity>  buffer_{};
};

#if defined(_MSC_VER)
#pragma warning(pop)
#endif

} // namespace chernobyl::client
