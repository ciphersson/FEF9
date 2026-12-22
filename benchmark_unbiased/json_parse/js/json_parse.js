"use strict";
const fs = require("fs");

const path = process.argv[2] || "json_50mb.json";
const text = fs.readFileSync(path, "utf8");
const data = JSON.parse(text);
let total = 0;
for (let i = 0; i < data.length; i++) {
    total += data[i].meta.nested.amount;
}
console.log(`count=${data.length}`);
console.log(`sum=${total}`);
