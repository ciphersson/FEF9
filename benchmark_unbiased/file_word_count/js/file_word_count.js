"use strict";
const fs = require("fs");

const path = process.argv[2] || "word_count_100mb.txt";
const buf = fs.readFileSync(path);
const counts = new Map();

let start = -1;
const lower = new Uint8Array(buf.length);
for (let i = 0; i < buf.length; i++) {
    let c = buf[i];
    if (c >= 65 && c <= 90) {
        lower[i] = c + 32;
        if (start === -1) start = i;
    } else if (c >= 97 && c <= 122) {
        lower[i] = c;
        if (start === -1) start = i;
    } else if (start !== -1) {
        const w = Buffer.from(lower.buffer, lower.byteOffset + start, i - start).toString("ascii");
        counts.set(w, (counts.get(w) || 0) + 1);
        start = -1;
    }
}
if (start !== -1) {
    const w = Buffer.from(lower.buffer, lower.byteOffset + start, buf.length - start).toString("ascii");
    counts.set(w, (counts.get(w) || 0) + 1);
}

const items = Array.from(counts.entries());
items.sort((a, b) => {
    if (a[1] !== b[1]) return b[1] - a[1];
    return a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0;
});

const limit = Math.min(100, items.length);
const out = [];
for (let i = 0; i < limit; i++) {
    out.push(`${items[i][0]} ${items[i][1]}`);
}
if (out.length > 0) {
    console.log(out.join("\n"));
}
