FEF9C ?= fef9c
CLANG ?= clang

.PHONY: all linux windows clean

all: linux

linux:
	@mkdir -p build
	$(FEF9C) check src/main.fef9
	$(FEF9C) lint src/main.fef9 --strict
	$(FEF9C) emit-ir src/main.fef9 --target=x86_64-unknown-linux-gnu -o build/fef9_doom9000_linux.ll
	$(CLANG) -O3 -DNDEBUG -ffunction-sections -fdata-sections build/fef9_doom9000_linux.ll hal/platform_gl.c -Wl,--gc-sections -s -lGL -lX11 -lm -lpthread -o build/fef9_doom9000
	@ls -lh build/fef9_doom9000

windows:
	powershell -ExecutionPolicy Bypass -File build_windows.ps1

clean:
	rm -rf build
