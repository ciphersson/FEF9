#include <iostream>
#include <vector>
constexpr size_t N = 512;
void lu_factorize(double* __restrict a) {
    for (size_t k = 0; k < N; ++k) {
        const double diag = a[k * N + k];
        for (size_t i = k + 1; i < N; ++i) a[k * N + i] /= diag;
        for (size_t j = k + 1; j < N; ++j) {
            const double b_kj = a[j * N + k];
            for (size_t i = k + 1; i < N; ++i) a[j * N + i] -= a[k * N + i] * b_kj;
        }
    }
}
int main() {
    std::vector<double> a(N * N, 1.0);
    for (size_t i = 0; i < N; ++i) a[i * N + i] = static_cast<double>(N);
    lu_factorize(a.data());
    std::cout << a[(N - 1) * N + (N - 1)] << "\n";
    return 0;
}
