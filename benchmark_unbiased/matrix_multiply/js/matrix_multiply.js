"use strict";

const N = 1024;
const a = new Float64Array(N * N);
const b = new Float64Array(N * N);
const c = new Float64Array(N * N);

for (let i = 0; i < N; i++) {
    const row = i * N;
    for (let j = 0; j < N; j++) {
        a[row + j] = ((i * 131 + j * 17) % 100) * 0.01;
        b[row + j] = ((i * 19 + j * 97) % 100) * 0.01;
    }
}

for (let i = 0; i < N; i++) {
    const iOff = i * N;
    for (let k = 0; k < N; k++) {
        const aIk = a[iOff + k];
        const kOff = k * N;
        for (let j = 0; j < N; j++) {
            c[iOff + j] += aIk * b[kOff + j];
        }
    }
}

let diagSum = 0.0;
for (let i = 0; i < N; i++) {
    diagSum += c[i * N + i];
}

console.log(`diag_sum_scaled=${Math.trunc(diagSum * 1000.0)}`);
console.log(`c00_scaled=${Math.trunc(c[0] * 1000.0)}`);
console.log(`clast_scaled=${Math.trunc(c[(N - 1) * N + (N - 1)] * 1000.0)}`);
