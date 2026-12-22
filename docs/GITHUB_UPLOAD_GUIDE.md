# GitHub First Upload Guide (`Prime TIme`)

This folder (`Prime TIme/`) is **100% clean and upload-ready**. It contains no build artifacts (`target/`, `.exe`, `.pdb`, `.ll`, `.o`, `.elf`, `.img`), no huge generated benchmark inputs, complete community files (`LICENSE`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `CHANGELOG.md`), GitHub Actions CI, issue/PR templates, dual-theme logo assets, formal spec, conformance suite, and full documentation.

---

## 1. Create the Empty Repository on GitHub
1. Go to GitHub -> **New repository**.
2. Name it `FEF9` (or your preferred name).
3. **Do NOT** initialize with a README, `.gitignore`, or license (they are already inside `Prime TIme/`).
4. Copy the repository URL (e.g. `https://github.com/<your-username>/FEF9.git`).

## 2. Initialize Git & Push from `Prime TIme/`

```powershell
cd "C:\Users\forre\Desktop\FEF9\FEF9_Phase2_Milestone\Prime TIme"
git init
git branch -M main
git add .
git status
git commit -m "FEF9 v1.0.0: Initial public release (self-hosted compiler, spec, conformance, docs)"
git remote add origin https://github.com/<your-username>/FEF9.git
git push -u origin main
```

## 3. Tag the `v1.0.0` Release

```powershell
git tag -a v1.0.0 -m "FEF9 v1.0.0"
git push origin v1.0.0
```

Then on GitHub -> **Releases** -> **Draft a new release** -> select tag `v1.0.0`, paste the `1.0.0` section from `CHANGELOG.md`, and publish!

## 4. Recommended GitHub Repository Settings
- **About / Description:** `Fast, safe, effect-checked, self-hosted systems programming language for humans, bare metal, and AI agents.`
- **Topics:** `programming-language`, `compiler`, `llvm`, `self-hosted`, `systems-programming`, `bare-metal`, `raspberry-pi-4`, `effect-system`, `ai-coding`, `fef9`
- **Features:** Enable **Issues**, **Discussions**, and **Private Vulnerability Reporting** (Security tab).
- **Branch protection:** Require the GitHub Actions CI workflow (`.github/workflows/ci.yml`) on `main`.
