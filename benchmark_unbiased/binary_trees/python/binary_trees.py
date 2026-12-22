def make_tree(depth):
    if depth > 0:
        return (make_tree(depth - 1), make_tree(depth - 1))
    return (None, None)


def check_tree(node):
    left, right = node
    if left is None:
        return 1
    return 1 + check_tree(left) + check_tree(right)


def main():
    min_depth = 4
    max_depth = 18
    stretch_depth = max_depth + 1
    total = 0

    stretch = make_tree(stretch_depth)
    stretch_check = check_tree(stretch)
    del stretch
    total += stretch_check
    print(f"stretch={stretch_check}")

    long_lived = make_tree(max_depth)

    for depth in range(min_depth, max_depth + 1, 2):
        iterations = 1 << (max_depth - depth + min_depth)
        check = 0
        for _ in range(iterations):
            check += check_tree(make_tree(depth))
        total += check
        print(f"d={depth} iter={iterations} check={check}")

    ll_check = check_tree(long_lived)
    del long_lived
    total += ll_check
    print(f"long_lived={ll_check}")
    print(f"total={total}")


if __name__ == "__main__":
    main()
