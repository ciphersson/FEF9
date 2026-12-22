import sys


def main():
    out_path = sys.argv[1] if len(sys.argv) > 1 else "out.pbm"
    w = 2000
    h = 2000
    max_iter = 50
    header = b"P4\n2000 2000\n"
    buf = bytearray(len(header) + h * (w // 8))
    buf[:len(header)] = header

    pos = len(header)
    inv_w = 2.0 / w
    inv_h = 2.0 / h
    for y in range(h):
        ci = y * inv_h - 1.0
        byte_acc = 0
        bit_num = 0
        for x in range(w):
            cr = x * inv_w - 1.5
            zr = 0.0
            zi = 0.0
            tr = 0.0
            ti = 0.0
            for _ in range(max_iter):
                if tr + ti > 4.0:
                    break
                zi = 2.0 * zr * zi + ci
                zr = tr - ti + cr
                tr = zr * zr
                ti = zi * zi
            byte_acc <<= 1
            if tr + ti <= 4.0:
                byte_acc |= 1
            bit_num += 1
            if bit_num == 8:
                buf[pos] = byte_acc
                pos += 1
                byte_acc = 0
                bit_num = 0

    with open(out_path, "wb") as f:
        f.write(buf)

    hv = 14695981039346656037
    prime = 1099511628211
    mask = 0xFFFFFFFFFFFFFFFF
    for b in buf:
        hv ^= b
        hv = (hv * prime) & mask
    print(hv)


if __name__ == "__main__":
    main()
