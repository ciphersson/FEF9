#include <cstdint>
#include <cstdio>
#include <cstdlib>

struct Node {
    Node* left;
    Node* right;
};

static Node* make_tree(int depth) {
    Node* n = static_cast<Node*>(std::malloc(sizeof(Node)));
    if (depth > 0) {
        n->left = make_tree(depth - 1);
        n->right = make_tree(depth - 1);
    } else {
        n->left = nullptr;
        n->right = nullptr;
    }
    return n;
}

static int64_t check_tree(const Node* n) {
    if (!n->left) {
        return 1;
    }
    return 1 + check_tree(n->left) + check_tree(n->right);
}

static void free_tree(Node* n) {
    if (n->left) {
        free_tree(n->left);
        free_tree(n->right);
    }
    std::free(n);
}

int main() {
    constexpr int min_depth = 4;
    constexpr int max_depth = 18;
    constexpr int stretch_depth = max_depth + 1;
    int64_t total = 0;

    Node* stretch = make_tree(stretch_depth);
    int64_t stretch_check = check_tree(stretch);
    free_tree(stretch);
    total += stretch_check;
    std::printf("stretch=%lld\n", static_cast<long long>(stretch_check));

    Node* long_lived = make_tree(max_depth);

    for (int depth = min_depth; depth <= max_depth; depth += 2) {
        int iterations = 1 << (max_depth - depth + min_depth);
        int64_t check = 0;
        for (int i = 0; i < iterations; ++i) {
            Node* t = make_tree(depth);
            check += check_tree(t);
            free_tree(t);
        }
        total += check;
        std::printf("d=%d iter=%d check=%lld\n", depth, iterations, static_cast<long long>(check));
    }

    int64_t ll_check = check_tree(long_lived);
    free_tree(long_lived);
    total += ll_check;
    std::printf("long_lived=%lld\n", static_cast<long long>(ll_check));
    std::printf("total=%lld\n", static_cast<long long>(total));
    return 0;
}
