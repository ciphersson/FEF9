#include <cstdint>
#include <cstdio>
#include <vector>

int main() {
    constexpr int N = 1024;
    std::vector<double> a(static_cast<size_t>(N) * N);
    std::vector<double> b(static_cast<size_t>(N) * N);
    std::vector<double> c(static_cast<size_t>(N) * N, 0.0);

    for (int i = 0; i < N; ++i) {
        for (int j = 0; j < N; ++j) {
            a[i * N + j] = static_cast<double>((i * 131 + j * 17) % 100) * 0.01;
            b[i * N + j] = static_cast<double>((i * 19 + j * 97) % 100) * 0.01;
        }
    }

    for (int i = 0; i < N; ++i) {
        const size_t i_off = static_cast<size_t>(i) * N;
        for (int k = 0; k < N; ++k) {
            const double a_ik = a[i_off + k];
            const size_t k_off = static_cast<size_t>(k) * N;
            for (int j = 0; j < N; ++j) {
                c[i_off + j] += a_ik * b[k_off + j];
            }
        }
    }

    double diag_sum = 0.0;
    for (int i = 0; i < N; ++i) {
        diag_sum += c[static_cast<size_t>(i) * N + i];
    }

    std::printf("diag_sum_scaled=%lld\n", static_cast<long long>(diag_sum * 1000.0));
    std::printf("c00_scaled=%lld\n", static_cast<long long>(c[0] * 1000.0));
    std::printf("clast_scaled=%lld\n", static_cast<long long>(c[static_cast<size_t>(N - 1) * N + (N - 1)] * 1000.0));
    return 0;
}
