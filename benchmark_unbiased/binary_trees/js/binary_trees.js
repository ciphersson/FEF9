"use strict";

function makeTree(depth) {
    if (depth > 0) {
        return { left: makeTree(depth - 1), right: makeTree(depth - 1) };
    }
    return { left: null, right: null };
}

function checkTree(node) {
    if (node.left === null) {
        return 1;
    }
    return 1 + checkTree(node.left) + checkTree(node.right);
}

const minDepth = 4;
const maxDepth = 18;
const stretchDepth = maxDepth + 1;
let total = 0;

const stretch = makeTree(stretchDepth);
const stretchCheck = checkTree(stretch);
total += stretchCheck;
console.log(`stretch=${stretchCheck}`);

const longLived = makeTree(maxDepth);

for (let depth = minDepth; depth <= maxDepth; depth += 2) {
    const iterations = 1 << (maxDepth - depth + minDepth);
    let check = 0;
    for (let i = 0; i < iterations; i++) {
        check += checkTree(makeTree(depth));
    }
    total += check;
    console.log(`d=${depth} iter=${iterations} check=${check}`);
}

const llCheck = checkTree(longLived);
total += llCheck;
console.log(`long_lived=${llCheck}`);
console.log(`total=${total}`);
