#include <cstdint>
#include <cstdio>
#include <string>

struct Parser {
    const char* p;
    const char* end;
    int64_t record_count = 0;
    int64_t amount_sum = 0;

    void skip_ws() {
        while (p < end) {
            char c = *p;
            if (c == ' ' || c == '\t' || c == '\n' || c == '\r') ++p;
            else break;
        }
    }

    bool parse_string(std::string& out) {
        skip_ws();
        if (p >= end || *p != '"') return false;
        ++p;
        out.clear();
        while (p < end) {
            char c = *p++;
            if (c == '"') return true;
            if (c == '\\') {
                if (p >= end) return false;
                char esc = *p++;
                switch (esc) {
                    case '"': out.push_back('"'); break;
                    case '\\': out.push_back('\\'); break;
                    case '/': out.push_back('/'); break;
                    case 'b': out.push_back('\b'); break;
                    case 'f': out.push_back('\f'); break;
                    case 'n': out.push_back('\n'); break;
                    case 'r': out.push_back('\r'); break;
                    case 't': out.push_back('\t'); break;
                    case 'u':
                        if (p + 4 > end) return false;
                        p += 4;
                        out.push_back('?');
                        break;
                    default: return false;
                }
            } else {
                out.push_back(c);
            }
        }
        return false;
    }

    bool parse_number(int64_t& val, bool& is_int) {
        skip_ws();
        is_int = true;
        bool neg = false;
        if (p < end && *p == '-') { neg = true; ++p; }
        if (p >= end) return false;
        int64_t v = 0;
        if (*p == '0') {
            ++p;
        } else if (*p >= '1' && *p <= '9') {
            while (p < end && *p >= '0' && *p <= '9') {
                v = v * 10 + (*p - '0');
                ++p;
            }
        } else {
            return false;
        }
        if (p < end && *p == '.') {
            is_int = false;
            ++p;
            while (p < end && *p >= '0' && *p <= '9') ++p;
        }
        if (p < end && (*p == 'e' || *p == 'E')) {
            is_int = false;
            ++p;
            if (p < end && (*p == '+' || *p == '-')) ++p;
            while (p < end && *p >= '0' && *p <= '9') ++p;
        }
        val = neg ? -v : v;
        return true;
    }

    bool match_lit(const char* lit) {
        while (*lit) {
            if (p >= end || *p != *lit) return false;
            ++p;
            ++lit;
        }
        return true;
    }

    bool parse_value(int depth, bool in_meta, bool in_nested, const std::string& key) {
        skip_ws();
        if (p >= end) return false;
        char c = *p;
        if (c == '{') {
            ++p;
            skip_ws();
            if (p < end && *p == '}') { ++p; return true; }
            std::string k;
            while (true) {
                if (!parse_string(k)) return false;
                skip_ws();
                if (p >= end || *p != ':') return false;
                ++p;
                bool child_meta = (depth == 1 && k == "meta");
                bool child_nested = (depth == 2 && in_meta && k == "nested");
                if (!parse_value(depth + 1, child_meta || (depth >= 2 && in_meta), child_nested || (depth >= 3 && in_nested), k)) {
                    return false;
                }
                skip_ws();
                if (p >= end) return false;
                if (*p == ',') { ++p; continue; }
                if (*p == '}') { ++p; return true; }
                return false;
            }
        }
        if (c == '[') {
            ++p;
            skip_ws();
            if (p < end && *p == ']') { ++p; return true; }
            std::string empty_k;
            while (true) {
                if (depth == 0) ++record_count;
                if (!parse_value(depth + 1, false, false, empty_k)) return false;
                skip_ws();
                if (p >= end) return false;
                if (*p == ',') { ++p; continue; }
                if (*p == ']') { ++p; return true; }
                return false;
            }
        }
        if (c == '"') {
            std::string tmp;
            return parse_string(tmp);
        }
        if (c == 't') return match_lit("true");
        if (c == 'f') return match_lit("false");
        if (c == 'n') return match_lit("null");
        if (c == '-' || (c >= '0' && c <= '9')) {
            int64_t val = 0;
            bool is_int = true;
            if (!parse_number(val, is_int)) return false;
            if (depth == 4 && in_meta && in_nested && key == "amount" && is_int) {
                amount_sum += val;
            }
            return true;
        }
        return false;
    }
};

int main(int argc, char** argv) {
    const char* path = (argc > 1) ? argv[1] : "json_50mb.json";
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

    Parser parser{buf.data(), buf.data() + buf.size()};
    std::string empty_k;
    if (!parser.parse_value(0, false, false, empty_k)) {
        std::fprintf(stderr, "JSON parse error\n");
        return 1;
    }
    std::printf("count=%lld\nsum=%lld\n",
                static_cast<long long>(parser.record_count),
                static_cast<long long>(parser.amount_sum));
    return 0;
}
