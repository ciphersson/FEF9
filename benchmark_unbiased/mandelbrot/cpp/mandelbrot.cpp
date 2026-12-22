#include <cstdint>
#include <cstdio>
#include <vector>

static uint64_t fnv1a_64(const uint8_t* data, size_t len) {
    uint64_t h = 14695981039346656037ULL;
    for (size_t i = 0; i < len; ++i) {
        h ^= static_cast<uint64_t>(data[i]);
        h *= 1099511628211ULL;
    }
    return h;
}

int main(int argc, char** argv) {
    const char* out_path = (argc > 1) ? argv[1] : "out.pbm";
    constexpr int W = 2000;
    constexpr int H = 2000;
    constexpr int MAX_ITER = 50;
    const char header[] = "P4\n2000 2000\n";
    constexpr size_t header_len = 13;
    constexpr size_t row_bytes = W / 8;
    constexpr size_t total_bytes = header_len + static_cast<size_t>(H) * row_bytes;

    std::vector<uint8_t> buf(total_bytes, 0);
    for (size_t i = 0; i < header_len; ++i) {
        buf[i] = static_cast<uint8_t>(header[i]);
    }

    size_t pos = header_len;
    for (int y = 0; y < H; ++y) {
        double ci = (2.0 * y) / H - 1.0;
        uint8_t byte_acc = 0;
        int bit_num = 0;
        for (int x = 0; x < W; ++x) {
            double cr = (2.0 * x) / W - 1.5;
            double zr = 0.0, zi = 0.0;
            double tr = 0.0, ti = 0.0;
            int iter = 0;
            while (iter < MAX_ITER && (tr + ti <= 4.0)) {
                zi = 2.0 * zr * zi + ci;
                zr = tr - ti + cr;
                tr = zr * zr;
                ti = zi * zi;
                ++iter;
            }
            byte_acc <<= 1;
            if (tr + ti <= 4.0) {
                byte_acc |= 1;
            }
            ++bit_num;
            if (bit_num == 8) {
                buf[pos++] = byte_acc;
                byte_acc = 0;
                bit_num = 0;
            }
        }
    }

    FILE* fp = std::fopen(out_path, "wb");
    if (!fp) {
        std::fprintf(stderr, "Failed to open %s\n", out_path);
        return 1;
    }
    size_t written = std::fwrite(buf.data(), 1, buf.size(), fp);
    std::fclose(fp);
    if (written != buf.size()) {
        std::fprintf(stderr, "Short write\n");
        return 1;
    }

    std::printf("%llu\n", static_cast<unsigned long long>(fnv1a_64(buf.data(), buf.size())));
    return 0;
}
