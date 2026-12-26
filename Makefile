# Shortcuts. The real build is CMake with Cargo and Gradle behind it, see README.md.
#
#   make              build everything this machine can
#   make run          start the server, with web/ read from disk and data in a temporary folder
#   make test         run all tests
#   make help         list the rest

PRESET ?= default
DATA ?= /tmp/hrm

.DEFAULT_GOAL := build
.PHONY: build desktop install run simulator test test-rust test-android test-sdk test-gallery check format clean help

build: ## Build everything this machine can, into build/dist
	cmake --preset $(PRESET)
	cmake --build --preset $(PRESET)

desktop: ## Build only the server, simulator and plugin, into build-desktop/dist
	$(MAKE) build PRESET=desktop

install: build ## Install the server to ~/.local/bin
	cmake --install build --prefix $(HOME)/.local

run: ## Start the server for development, with DATA=/tmp/hrm
	cargo run -p hrm-server -- --data-dir $(DATA)

simulator: ## Pair a simulated watch, with CODE=123456 from the dashboard
	cargo run -p hrm-simulator -- --code $(CODE)

test: test-rust test-sdk test-gallery test-android ## Run all tests

test-rust:
	cargo test --workspace

test-android:
	cd android && ./gradlew test

test-sdk: ## Test the libraries in sdk/. Needs Bun, Go, .NET, uv and a C compiler.
	cd sdk/npm && bun install --frozen-lockfile && bun run build && bun test
	cd sdk/go && go vet ./... && go test ./...
	cd sdk/csharp && dotnet run --project Tests
	cd sdk/python && uv run --no-project --with websockets --with-editable . python -m unittest discover -s tests
	cd sdk/c && bun test
	cargo test -p open-hrmonitor

test-gallery:
	cd gallery-srv && bun install --frozen-lockfile && bun run check && bun test

check: ## What CI looks at besides the tests
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings
	bun tools/locales.ts --check
	bun tools/gallery.ts --check

format: ## Format the Rust code
	cargo fmt --all

clean: ## Remove what was built
	cmake -E rm -rf build build-desktop build-debug
	cargo clean

help: ## Show this list
	@sed -n 's/^\([a-z-]*\):.*## \(.*\)/  make \1	\2/p' $(MAKEFILE_LIST) | expand -t 20
