#include <cstdint>
#include <cstdio>
#include <regex>
#include <string>
#include <vector>

struct Freq {
    char ch;
    double p;
};

static uint32_t seed = 42;
static double gen_random(double max_val) {
    constexpr uint32_t IM = 139968;
    constexpr uint32_t IA = 3877;
    constexpr uint32_t IC = 29573;
    seed = (seed * IA + IC) % IM;
    return max_val * seed / IM;
}

static void make_cumulative(std::vector<Freq>& table) {
    double cp = 0.0;
    for (auto& f : table) {
        cp += f.p;
        f.p = cp;
    }
}

static void repeat_fasta(std::string& out, const std::string& alu, int n) {
    int pos = 0;
    int col = 0;
    int alen = static_cast<int>(alu.size());
    for (int i = 0; i < n; ++i) {
        out.push_back(alu[pos]);
        pos = (pos + 1) % alen;
        if (++col == 60) { out.push_back('\n'); col = 0; }
    }
    if (col != 0) out.push_back('\n');
}

static void random_fasta(std::string& out, const std::vector<Freq>& table, int n) {
    int col = 0;
    for (int i = 0; i < n; ++i) {
        double r = gen_random(1.0);
        char c = table.back().ch;
        for (const auto& f : table) {
            if (r < f.p) { c = f.ch; break; }
        }
        out.push_back(c);
        if (++col == 60) { out.push_back('\n'); col = 0; }
    }
    if (col != 0) out.push_back('\n');
}

int main() {
    constexpr int N = 100000; // 2N + 3N + 5N = 1,000,000 bases
    const std::string alu =
        "GGCCGGGCGCGGTGGCTCACGCCTGTAATCCCAGCACTTTGGGAGGCCGAGGCGGGCGGATCACCTGAGGTCAGGAGTTC"
        "GAGACCAGCCTGGCCAACATGGTGAAACCCCGTCTCTACTAAAAATACAAAAATTAGCCGGGCGTGGTGGCGCGCGCCTG"
        "TAATCCCAGCTACTCGGGAGGCTGAGGCAGGAGAATCGCTTGAACCCGGGAGGCGGAGGTTGCAGTGAGCCGAGATCGCG"
        "CCACTGCACTCCAGCCTGGGCGACAGAGCGAGACTCCGTCTCAAAAA";

    std::vector<Freq> iub = {
        {'a', 0.27}, {'c', 0.12}, {'g', 0.12}, {'t', 0.27},
        {'B', 0.02}, {'D', 0.02}, {'H', 0.02}, {'K', 0.02},
        {'M', 0.02}, {'N', 0.02}, {'R', 0.02}, {'S', 0.02},
        {'V', 0.02}, {'W', 0.02}, {'Y', 0.02},
    };
    std::vector<Freq> homosapiens = {
        {'a', 0.3029549426680}, {'c', 0.1979883004921},
        {'g', 0.1975473066391}, {'t', 0.3015094502008},
    };
    make_cumulative(iub);
    make_cumulative(homosapiens);

    std::string raw;
    raw.reserve(1050000);
    raw += ">ONE Homo sapiens alu\n";
    repeat_fasta(raw, alu, 2 * N);
    raw += ">TWO IUB ambiguity codes\n";
    random_fasta(raw, iub, 3 * N);
    raw += ">THREE Homo sapiens frequency\n";
    random_fasta(raw, homosapiens, 5 * N);

    std::regex strip_re(">.*\\n|\\n");
    std::string seq = std::regex_replace(raw, strip_re, "");
    std::printf("length=%zu\n", seq.size());

    const char* patterns[] = {
        "agggtaaa|tttaccct",
        "[cgt]gggtaaa|tttaccc[acg]",
        "a[act]ggtaaa|tttacc[agt]t",
        "ag[act]gtaaa|tttac[agt]ct",
        "agg[act]taaa|ttta[agt]cct",
        "aggg[acg]aaa|ttt[cgt]ccct",
        "agggt[cgt]aa|tt[acg]accct",
        "agggta[cgt]a|t[acg]taccct",
        "agggtaa[cgt]|[acg]ttaccct",
    };

    for (const char* p : patterns) {
        std::regex re(p, std::regex_constants::icase | std::regex_constants::ECMAScript);
        size_t count = 0;
        for (std::sregex_iterator it(seq.begin(), seq.end(), re), end; it != end; ++it) {
            ++count;
        }
        std::printf("%s %zu\n", p, count);
    }
    return 0;
}
