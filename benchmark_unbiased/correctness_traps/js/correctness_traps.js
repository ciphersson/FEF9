"use strict";
const fs = require("fs");
const path = require("path");

const dir = process.argv[2] || "inputs";

// Trap 1: i64 overflow (JS Number is IEEE-754 f64; test BigInt exact vs Number precision loss)
const numOvf = 9223372036854775807 + 1;
const bigOvf = 9223372036854775807n + 1n;
console.log(`overflow_number=${numOvf} overflow_bigint=${bigOvf}`);

// Trap 2: empty file
const emptyBuf = fs.readFileSync(path.join(dir, "empty.txt"));
console.log(`empty_bytes=${emptyBuf.length}`);

// Trap 3: UTF-16 code units vs Unicode scalar values vs UTF-8 bytes on "café🚀"
const utf8Buf = fs.readFileSync(path.join(dir, "utf8_sample.txt"));
const str = utf8Buf.toString("utf8");
const cpList = Array.from(str);
console.log(
    `utf8_bytes=${utf8Buf.length} str_len_utf16=${str.length} idx3_utf16=${JSON.stringify(str[3])} ` +
    `codepoints=${cpList.length} idx3_cp=${JSON.stringify(cpList[3])}`
);

// Trap 4: sorting mixed-case strings (default JS sort is UTF-16 code unit order)
const words = ["Banana", "apple", "Cherry", "apricot", "APPLE"];
words.sort();
console.log(`sorted=${words.join(",")}`);
