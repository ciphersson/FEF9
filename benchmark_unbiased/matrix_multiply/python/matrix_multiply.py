def main():
    n = 1024
    a = [((i * 131 + j * 17) % 100) * 0.01 for i in range(n) for j in range(n)]
    b = [((i * 19 + j * 97) % 100) * 0.01 for i in range(n) for j in range(n)]
    c = [0.0] * (n * n)

    for i in range(n):
        i_off = i * n
        for k in range(n):
            a_ik = a[i_off + k]
            k_off = k * n
            for j in range(n):
                c[i_off + j] += a_ik * b[k_off + j]

    diag_sum = sum(c[i * n + i] for i in range(n))
    print(f"diag_sum_scaled={int(diag_sum * 1000.0)}")
    print(f"c00_scaled={int(c[0] * 1000.0)}")
    print(f"clast_scaled={int(c[(n - 1) * n + (n - 1)] * 1000.0)}")


if __name__ == "__main__":
    main()
