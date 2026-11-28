.PHONY: check test release iso qemu lint loc clean

SHELL := /bin/bash
CARGO ?= cargo
PROFILE_DIR := archiso-profile
WORK_DIR := work
OUT_DIR := out
ISO_NAME := onyx-os-x86_64.iso

check:
	$(CARGO) check --workspace

test:
	$(CARGO) test --workspace

release:
	$(CARGO) build --release --workspace

lint:
	$(CARGO) clippy --workspace --all-targets
	bash -n scripts/*.sh $(PROFILE_DIR)/profiledef.sh $(PROFILE_DIR)/airootfs/usr/local/bin/onyx-session
	@if command -v shellcheck >/dev/null 2>&1; then \
		shellcheck scripts/*.sh $(PROFILE_DIR)/profiledef.sh $(PROFILE_DIR)/airootfs/usr/local/bin/onyx-session; \
	else \
		echo "shellcheck not installed; skipping shellcheck"; \
	fi

iso: release
	@mkdir -p $(PROFILE_DIR)/airootfs/usr/local/bin
	cp target/release/onyxd $(PROFILE_DIR)/airootfs/usr/local/bin/
	cp target/release/onyx-ctl $(PROFILE_DIR)/airootfs/usr/local/bin/
	cp target/release/onyx-compositor $(PROFILE_DIR)/airootfs/usr/local/bin/
	cp target/release/onyx-shell $(PROFILE_DIR)/airootfs/usr/local/bin/
	cp target/release/onyx-term $(PROFILE_DIR)/airootfs/usr/local/bin/
	cp target/release/onyx-files $(PROFILE_DIR)/airootfs/usr/local/bin/
	cp target/release/onyx-monitor $(PROFILE_DIR)/airootfs/usr/local/bin/
	cp target/release/onyx-setup $(PROFILE_DIR)/airootfs/usr/local/bin/
	cp target/release/onyx-code $(PROFILE_DIR)/airootfs/usr/local/bin/
	cp target/release/onyx-pkg $(PROFILE_DIR)/airootfs/usr/local/bin/
	cp target/release/onyx-settings $(PROFILE_DIR)/airootfs/usr/local/bin/
	cp target/release/onyx-ai $(PROFILE_DIR)/airootfs/usr/local/bin/
	sudo mkarchiso -v -w $(WORK_DIR) -o $(OUT_DIR) $(PROFILE_DIR)

qemu:
	./scripts/run-qemu.sh $(OUT_DIR)/$(ISO_NAME)

loc:
	@echo "=== Onyx OS Lines of Code ==="
	@for dir in crates/*; do \
		if [ -d "$$dir" ]; then \
			count=$$(find "$$dir" -type f \( -name '*.rs' -o -name '*.glsl' -o -name '*.wgsl' -o -name '*.toml' \) -exec cat {} + | wc -l); \
			printf "%-25s %8d LOC\n" "$$dir" "$$count"; \
		fi; \
	done
	@arch_count=$$(find $(PROFILE_DIR) scripts -type f -exec cat {} + 2>/dev/null | wc -l); \
	printf "%-25s %8d LOC\n" "archiso+scripts" "$$arch_count"
	@total=$$(find crates $(PROFILE_DIR) scripts -type f -exec cat {} + 2>/dev/null | wc -l); \
	printf "%-25s %8d LOC\n" "TOTAL" "$$total"

clean:
	$(CARGO) clean
	rm -rf $(WORK_DIR) $(OUT_DIR)
