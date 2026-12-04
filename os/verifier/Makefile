CARGO ?= cargo
NASM ?= nasm
OBJCOPY ?= objcopy
GRUB_FILE ?= grub-file
QEMU ?= qemu-system-x86_64
PYTHON ?= python3
ACCEL ?= tcg
RUNS ?= 30

CARGO_TARGET_DIR ?= ../../target
export CARGO_TARGET_DIR := $(abspath $(CARGO_TARGET_DIR))
TARGET := x86_64-unknown-none
TARGET_CONFIG := target.$(TARGET).rustflags=["--cfg","curve25519_dalek_backend=\"serial\"","-C","relocation-model=static"]
OUT := $(CARGO_TARGET_DIR)/blockrock-verifier
ELF := $(OUT)/verifier.elf
WORKSPACE := ../../Cargo.toml

.PHONY: all test bench
all:
	mkdir -p "$(OUT)"
	NASM="$(NASM)" $(CARGO) build --offline --locked --release --target $(TARGET) \
		--features bare-metal --bin verifier --config '$(TARGET_CONFIG)'
	$(OBJCOPY) -O elf32-i386 --strip-all "$(CARGO_TARGET_DIR)/$(TARGET)/release/verifier" "$(ELF)"
	$(GRUB_FILE) --is-x86-multiboot "$(ELF)"
	wc -c "$(ELF)"

test: all
	$(CARGO) build --offline --locked --manifest-path $(WORKSPACE) -p blockrock-core-lib --example profile_brpf
	@set -eu; \
		BLOCKROCK_REPLAY_CORPUS=$$(mktemp -d); export BLOCKROCK_REPLAY_CORPUS; \
		trap 'rm -rf -- "$$BLOCKROCK_REPLAY_CORPUS"' EXIT; \
		$(CARGO) test --offline --locked --manifest-path $(WORKSPACE) -p blockrock-core-lib \
			--test audit_vectors generate_replay_corpus; \
		$(CARGO) test --offline --locked -- --include-ignored --nocapture; \
		PYTHON="$(PYTHON)" QEMU="$(QEMU)" ./test-qemu.sh "$(ACCEL)" "$(ELF)" "$(CARGO_TARGET_DIR)/debug/examples/profile_brpf"

bench: all
	$(CARGO) build --offline --locked --manifest-path $(WORKSPACE) -p blockrock-core-lib --example verifier_bench_fixture
	QEMU="$(QEMU)" "$(PYTHON)" run-qemu.py bench "$(ACCEL)" "$(ELF)" "$(CARGO_TARGET_DIR)/debug/examples/verifier_bench_fixture" --runs "$(RUNS)"
