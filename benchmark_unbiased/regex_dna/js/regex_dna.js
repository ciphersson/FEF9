"use strict";

let seed = 42;
function genRandom(maxVal) {
    const IM = 139968;
    const IA = 3877;
    const IC = 29573;
    seed = (seed * IA + IC) % IM;
    return (maxVal * seed) / IM;
}

function makeCumulative(table) {
    let cp = 0.0;
    for (const f of table) {
        cp += f.p;
        f.p = cp;
    }
}

function repeatFasta(alu, n) {
    const out = [];
    let pos = 0;
    let col = 0;
    const alen = alu.length;
    for (let i = 0; i < n; i++) {
        out.push(alu[pos]);
        pos = (pos + 1) % alen;
        if (++col === 60) { out.push("\n"); col = 0; }
    }
    if (col !== 0) out.push("\n");
    return out.join("");
}

function randomFasta(table, n) {
    const out = [];
    let col = 0;
    const last = table[table.length - 1].ch;
    for (let i = 0; i < n; i++) {
        const r = genRandom(1.0);
        let c = last;
        for (let j = 0; j < table.length; j++) {
            if (r < table[j].p) { c = table[j].ch; break; }
        }
        out.push(c);
        if (++col === 60) { out.push("\n"); col = 0; }
    }
    if (col !== 0) out.push("\n");
    return out.join("");
}

const N = 100000;
const alu =
    "GGCCGGGCGCGGTGGCTCACGCCTGTAATCCCAGCACTTTGGGAGGCCGAGGCGGGCGGATCACCTGAGGTCAGGAGTTC" +
    "GAGACCAGCCTGGCCAACATGGTGAAACCCCGTCTCTACTAAAAATACAAAAATTAGCCGGGCGTGGTGGCGCGCGCCTG" +
    "TAATCCCAGCTACTCGGGAGGCTGAGGCAGGAGAATCGCTTGAACCCGGGAGGCGGAGGTTGCAGTGAGCCGAGATCGCG" +
    "CCACTGCACTCCAGCCTGGGCGACAGAGCGAGACTCCGTCTCAAAAA";

const iub = [
    { ch: "a", p: 0.27 }, { ch: "c", p: 0.12 }, { ch: "g", p: 0.12 }, { ch: "t", p: 0.27 },
    { ch: "B", p: 0.02 }, { ch: "D", p: 0.02 }, { ch: "H", p: 0.02 }, { ch: "K", p: 0.02 },
    { ch: "M", p: 0.02 }, { ch: "N", p: 0.02 }, { ch: "R", p: 0.02 }, { ch: "S", p: 0.02 },
    { ch: "V", p: 0.02 }, { ch: "W", p: 0.02 }, { ch: "Y", p: 0.02 },
];
const homosapiens = [
    { ch: "a", p: 0.3029549426680 }, { ch: "c", p: 0.1979883004921 },
    { ch: "g", p: 0.1975473066391 }, { ch: "t", p: 0.3015094502008 },
];
makeCumulative(iub);
makeCumulative(homosapiens);

const raw =
    ">ONE Homo sapiens alu\n" + repeatFasta(alu, 2 * N) +
    ">TWO IUB ambiguity codes\n" + randomFasta(iub, 3 * N) +
    ">THREE Homo sapiens frequency\n" + randomFasta(homosapiens, 5 * N);

const seq = raw.replace(/>.*\n|\n/g, "");
console.log(`length=${seq.length}`);

const patterns = [
    "agggtaaa|tttaccct",
    "[cgt]gggtaaa|tttaccc[acg]",
    "a[act]ggtaaa|tttacc[agt]t",
    "ag[act]gtaaa|tttac[agt]ct",
    "agg[act]taaa|ttta[agt]cct",
    "aggg[acg]aaa|ttt[cgt]ccct",
    "agggt[cgt]aa|tt[acg]accct",
    "agggta[cgt]a|t[acg]taccct",
    "agggtaa[cgt]|[acg]ttaccct",
];

for (const p of patterns) {
    const m = seq.match(new RegExp(p, "gi"));
    console.log(`${p} ${m ? m.length : 0}`);
}
