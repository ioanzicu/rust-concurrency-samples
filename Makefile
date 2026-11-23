.PHONY: help new-ex run test check fmt clippy nix-shell nix-build nix-run clean

CRATE ?= sandbox
EX    ?= hello
EX_DIR = demos/$(CRATE)/examples
EX_FILE = $(EX_DIR)/$(EX).rs

help:
	@echo "Usage:"
	@echo "  make new-ex EX=vec_iter          Create $(EX_DIR)/vec_iter.rs with fn main()"
	@echo "  make run EX=vec_iter             Run a single example file in $(CRATE)"
	@echo "  make test EX=vec_iter            Run tests in $(CRATE)"
	@echo "  make check                       Run cargo check across all targets"
	@echo "  make fmt                         Format all workspace code"
	@echo "  make clippy                      Lint all workspace code"
	@echo "  make nix-shell                   Enter the Nix dev shell"
	@echo "  make nix-build [PKG=name]        Build Nix package output (default: default)"
	@echo "  make nix-run [PKG=name]          Run Nix package output (default: default)"
	@echo "  make clean                       Remove Cargo target artifacts"

new-ex:
	@test -n "$(EX)" || (echo "Set EX=example_name"; exit 1)
	@mkdir -p "$(EX_DIR)"
	@if [ -e "$(EX_FILE)" ]; then echo "File already exists: $(EX_FILE)"; exit 1; fi
	@printf 'fn main() {\n    println!("Running %s!");\n}\n' "$(EX)" > "$(EX_FILE)"
	@echo "Created $(EX_FILE)"

run:
	cargo run -p "$(CRATE)" --example "$(EX)"

test:
	cargo test -p "$(CRATE)"

check:
	cargo check --workspace --all-targets

fmt:
	cargo fmt --all

clippy:
	cargo clippy --workspace --all-targets -- -D warnings

nix-shell:
	nix develop

PKG ?= default

nix-build:
ifeq ($(PKG),default)
	nix build
else
	nix build ".#$(PKG)"
endif

nix-run:
ifeq ($(PKG),default)
	nix run
else
	nix run ".#$(PKG)"
endif

clean:
	cargo clean
