"use strict";
const fs = require("fs");

const outPath = process.argv[2] || "out.pbm";
const W = 2000;
const H = 2000;
const MAX_ITER = 50;
const header = Buffer.from("P4\n2000 2000\n", "ascii");
const rowBytes = W / 8;
const buf = Buffer.allocUnsafe(header.length + H * rowBytes);
header.copy(buf, 0);

let pos = header.length;
for (let y = 0; y < H; y++) {
    const ci = (2.0 * y) / H - 1.0;
    let byteAcc = 0;
    let bitNum = 0;
    for (let x = 0; x < W; x++) {
        const cr = (2.0 * x) / W - 1.5;
        let zr = 0.0, zi = 0.0, tr = 0.0, ti = 0.0;
        let iter = 0;
        while (iter < MAX_ITER && tr + ti <= 4.0) {
            zi = 2.0 * zr * zi + ci;
            zr = tr - ti + cr;
            tr = zr * zr;
            ti = zi * zi;
            iter++;
        }
        byteAcc = (byteAcc << 1) | (tr + ti <= 4.0 ? 1 : 0);
        bitNum++;
        if (bitNum === 8) {
            buf[pos++] = byteAcc;
            byteAcc = 0;
            bitNum = 0;
        }
    }
}

fs.writeFileSync(outPath, buf);

let h = 14695981039346656037n;
const prime = 1099511628211n;
const mask = 0xffffffffffffffffn;
for (let i = 0; i < buf.length; i++) {
    h ^= BigInt(buf[i]);
    h = (h * prime) & mask;
}
console.log(h.toString());
