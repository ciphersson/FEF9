#include <cstdint>
#include <iostream>
#include <vector>
uint64_t bench_arena(size_t iters) {
    constexpr size_t ARENA_SIZE = 64 * 1024 * 1024;
    std::vector<uint8_t> buf(ARENA_SIZE);
    size_t cursor = 0; uint64_t checksum = 0;
    for (size_t i = 0; i < iters; ++i) {
        size_t size = 16 + ((i * 31) % 240);
        size_t aligned = (cursor + 15) & ~size_t(15);
        if (aligned + size > ARENA_SIZE) aligned = 0;
        buf[aligned] = static_cast<uint8_t>(i & 0xFF);
        checksum += buf[aligned]; cursor = aligned + size;
    }
    return checksum;
}
int main() { std::cout << bench_arena(1'000'000) << "\n"; return 0; }
