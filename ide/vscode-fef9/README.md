# FEF9 VS Code Extension (`v0.8.0`)

Editor support for **FEF9** (`.fef9`) powered by `fef9c lsp`.

## Features
- TextMate syntax highlighting covering `v0.6`-`v0.8` keywords, generics, effects, `@json`/`@packed`/`@test`/`@repr(C)` attributes, strings, and operators.
- Live diagnostics via `fef9c lsp` (`textDocument/publishDiagnostics`): syntax, types (`E03xx`), borrows/no-lifetimes (`E04xx`), effects (`E05xx`), FFI audits (`E09xx`), and lints (`L0101`-`L0104`).
- Hover (signature, declared and inferred effects, doc comments).
- Autocomplete (`std::` modules, struct fields/methods, keywords, types, locals).
- Go-to-definition across files, find references, workspace rename, document symbols, semantic tokens, and format-on-save.
- Inline inferred effect inlay hints (`--effect-inlay-hints`).
- Built-in tasks and `$fef9c` problem matcher (see `tasks.example.json`).

## Local Setup
1. Build `fef9c` in release mode (`cargo build --release` inside `fef9c/`).
2. Add `fef9c/target/release` to `PATH` or set `"fef9.serverPath"` in VS Code settings.
3. For LSP client activation inside VS Code, install `vscode-languageclient` inside this folder (`npm install vscode-languageclient`) and symlink or copy `ide/vscode-fef9` into `~/.vscode/extensions/fef9-lang-0.8.0`.
