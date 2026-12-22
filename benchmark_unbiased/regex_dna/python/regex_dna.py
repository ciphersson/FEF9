import re

IM = 139968
IA = 3877
IC = 29573
seed = 42


def gen_random(max_val):
    global seed
    seed = (seed * IA + IC) % IM
    return (max_val * seed) / IM


def make_cumulative(table):
    cp = 0.0
    out = []
    for ch, p in table:
        cp += p
        out.append((ch, cp))
    return out


def repeat_fasta(alu, n):
    out = []
    pos = 0
    col = 0
    alen = len(alu)
    for _ in range(n):
        out.append(alu[pos])
        pos = (pos + 1) % alen
        col += 1
        if col == 60:
            out.append("\n")
            col = 0
    if col != 0:
        out.append("\n")
    return "".join(out)


def random_fasta(table, n):
    out = []
    col = 0
    last = table[-1][0]
    for _ in range(n):
        r = gen_random(1.0)
        c = last
        for ch, cp in table:
            if r < cp:
                c = ch
                break
        out.append(c)
        col += 1
        if col == 60:
            out.append("\n")
            col = 0
    if col != 0:
        out.append("\n")
    return "".join(out)


def main():
    n = 100_000
    alu = (
        "GGCCGGGCGCGGTGGCTCACGCCTGTAATCCCAGCACTTTGGGAGGCCGAGGCGGGCGGATCACCTGAGGTCAGGAGTTC"
        "GAGACCAGCCTGGCCAACATGGTGAAACCCCGTCTCTACTAAAAATACAAAAATTAGCCGGGCGTGGTGGCGCGCGCCTG"
        "TAATCCCAGCTACTCGGGAGGCTGAGGCAGGAGAATCGCTTGAACCCGGGAGGCGGAGGTTGCAGTGAGCCGAGATCGCG"
        "CCACTGCACTCCAGCCTGGGCGACAGAGCGAGACTCCGTCTCAAAAA"
    )
    iub = make_cumulative([
        ("a", 0.27), ("c", 0.12), ("g", 0.12), ("t", 0.27),
        ("B", 0.02), ("D", 0.02), ("H", 0.02), ("K", 0.02),
        ("M", 0.02), ("N", 0.02), ("R", 0.02), ("S", 0.02),
        ("V", 0.02), ("W", 0.02), ("Y", 0.02),
    ])
    homosapiens = make_cumulative([
        ("a", 0.3029549426680), ("c", 0.1979883004921),
        ("g", 0.1975473066391), ("t", 0.3015094502008),
    ])

    raw = (
        ">ONE Homo sapiens alu\n" + repeat_fasta(alu, 2 * n)
        + ">TWO IUB ambiguity codes\n" + random_fasta(iub, 3 * n)
        + ">THREE Homo sapiens frequency\n" + random_fasta(homosapiens, 5 * n)
    )
    seq = re.sub(r">.*\n|\n", "", raw)
    print(f"length={len(seq)}")

    patterns = [
        "agggtaaa|tttaccct",
        "[cgt]gggtaaa|tttaccc[acg]",
        "a[act]ggtaaa|tttacc[agt]t",
        "ag[act]gtaaa|tttac[agt]ct",
        "agg[act]taaa|ttta[agt]cct",
        "aggg[acg]aaa|ttt[cgt]ccct",
        "agggt[cgt]aa|tt[acg]accct",
        "agggta[cgt]a|t[acg]taccct",
        "agggtaa[cgt]|[acg]ttaccct",
    ]
    for p in patterns:
        cnt = len(re.findall(p, seq, re.IGNORECASE))
        print(f"{p} {cnt}")


if __name__ == "__main__":
    main()
