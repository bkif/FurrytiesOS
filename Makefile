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
	@mkdir -p $(PROFILE_DIR)/airootfs/usr/local/bin $(OUT_DIR)
	@for bin in onyxd onyx-ctl onyx-compositor onyx-shell onyx-term onyx-files onyx-monitor onyx-setup onyx-code onyx-pkg onyx-settings onyx-ai; do \
		install -Dm755 "target/release/$$bin" "$(PROFILE_DIR)/airootfs/usr/local/bin/$$bin"; \
		strip --strip-unneeded "$(PROFILE_DIR)/airootfs/usr/local/bin/$$bin" 2>/dev/null || true; \
	done
	chmod 755 $(PROFILE_DIR)/airootfs/usr/local/bin/onyx-session
	sudo mkarchiso -v -w $(WORK_DIR) -o $(OUT_DIR) $(PROFILE_DIR)
	@(cd $(OUT_DIR) && for f in *.iso; do [ -f "$$f" ] && sha256sum "$$f" > "$$f.sha256"; done)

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
