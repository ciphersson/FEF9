#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

static inline bool is_alpha(unsigned char c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z');
}

static inline char to_lower_ascii(unsigned char c) {
    return (c >= 'A' && c <= 'Z') ? static_cast<char>(c + 32) : static_cast<char>(c);
}

int main(int argc, char** argv) {
    const char* path = (argc > 1) ? argv[1] : "word_count_100mb.txt";
    FILE* fp = std::fopen(path, "rb");
    if (!fp) {
        std::fprintf(stderr, "Failed to open %s\n", path);
        return 1;
    }
    std::fseek(fp, 0, SEEK_END);
    long fsize = std::ftell(fp);
    std::fseek(fp, 0, SEEK_SET);
    std::string buf(static_cast<size_t>(fsize), '\0');
    if (fsize > 0) {
        size_t got = std::fread(buf.data(), 1, static_cast<size_t>(fsize), fp);
        buf.resize(got);
    }
    std::fclose(fp);

    std::unordered_map<std::string, uint64_t> counts;
    counts.reserve(4096);
    std::string word;
    word.reserve(64);

    for (unsigned char c : buf) {
        if (is_alpha(c)) {
            word.push_back(to_lower_ascii(c));
        } else if (!word.empty()) {
            counts[word] += 1;
            word.clear();
        }
    }
    if (!word.empty()) {
        counts[word] += 1;
    }

    std::vector<std::pair<std::string_view, uint64_t>> items;
    items.reserve(counts.size());
    for (const auto& kv : counts) {
        items.emplace_back(kv.first, kv.second);
    }
    std::sort(items.begin(), items.end(), [](const auto& a, const auto& b) {
        if (a.second != b.second) return a.second > b.second;
        return a.first < b.first;
    });

    size_t limit = std::min<size_t>(100, items.size());
    for (size_t i = 0; i < limit; ++i) {
        std::printf("%.*s %llu\n",
                    static_cast<int>(items[i].first.size()),
                    items[i].first.data(),
                    static_cast<unsigned long long>(items[i].second));
    }
    return 0;
}
