#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <limits>
#include <string>
#include <vector>

int main(int argc, char** argv) {
    std::string dir = (argc > 1) ? argv[1] : "inputs";
    std::string empty_path = dir + "\\empty.txt";
    std::string utf8_path = dir + "\\utf8_sample.txt";

    // Trap 1: signed i64 overflow via volatile to prevent constant folding
    volatile int64_t a = std::numeric_limits<int64_t>::max();
    volatile int64_t b = 1;
    // Note: signed integer overflow is UB in C++
    int64_t ovf = a + b;
    std::printf("overflow=%lld\n", static_cast<long long>(ovf));

    // Trap 2: empty file
    FILE* fp = std::fopen(empty_path.c_str(), "rb");
    if (!fp) {
        std::printf("empty_bytes=OPEN_ERROR\n");
    } else {
        std::fseek(fp, 0, SEEK_END);
        long sz = std::ftell(fp);
        std::fclose(fp);
        std::printf("empty_bytes=%ld\n", sz);
    }

    // Trap 3: byte vs Unicode length/indexing on UTF-8 "café🚀"
    FILE* uf = std::fopen(utf8_path.c_str(), "rb");
    if (!uf) {
        std::printf("utf8_len=OPEN_ERROR\n");
    } else {
        std::string s;
        char tmp[64];
        size_t n = std::fread(tmp, 1, sizeof(tmp), uf);
        std::fclose(uf);
        s.assign(tmp, n);
        unsigned char idx3 = (s.size() > 3) ? static_cast<unsigned char>(s[3]) : 0;
        std::printf("utf8_len=%zu utf8_idx3_byte=0x%02x (std::string is byte-indexed)\n", s.size(), idx3);
    }

    // Trap 4: sorting mixed-case strings
    std::vector<std::string> words = {"Banana", "apple", "Cherry", "apricot", "APPLE"};
    std::sort(words.begin(), words.end());
    std::printf("sorted=");
    for (size_t i = 0; i < words.size(); ++i) {
        if (i > 0) std::printf(",");
        std::printf("%s", words[i].c_str());
    }
    std::printf("\n");
    return 0;
}
