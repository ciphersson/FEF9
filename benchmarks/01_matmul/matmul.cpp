#include <cstdlib>
#include <iostream>
#ifdef _WIN32
#include <malloc.h>
#endif
constexpr size_t N = 1024;
void bench_matmul(const double* __restrict a, const double* __restrict b, double* __restrict out) {
    for (size_t j = 0; j < N; ++j)
        for (size_t k = 0; k < N; ++k) {
            const double b_kj = b[j * N + k];
            for (size_t i = 0; i < N; ++i) out[j * N + i] += a[k * N + i] * b_kj;
        }
}
int main() {
#ifdef _WIN32
    auto* a = static_cast<double*>(_aligned_malloc(N * N * sizeof(double), 64));
    auto* b = static_cast<double*>(_aligned_malloc(N * N * sizeof(double), 64));
    auto* out = static_cast<double*>(_aligned_malloc(N * N * sizeof(double), 64));
#else
    auto* a = static_cast<double*>(std::aligned_alloc(64, N * N * sizeof(double)));
    auto* b = static_cast<double*>(std::aligned_alloc(64, N * N * sizeof(double)));
    auto* out = static_cast<double*>(std::aligned_alloc(64, N * N * sizeof(double)));
#endif
    for (size_t i = 0; i < N * N; ++i) { a[i] = 1.0; b[i] = 1.0; out[i] = 0.0; }
    bench_matmul(a, b, out);
    std::cout << out[0] << "\n";
#ifdef _WIN32
    _aligned_free(a); _aligned_free(b); _aligned_free(out);
#else
    std::free(a); std::free(b); std::free(out);
#endif
    return 0;
}
