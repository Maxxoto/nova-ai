# Makefile for the Ruoxi / nova-ai monorepo

.PHONY: help install test lint format clean shell shell-dev shell-ui shell-test shell-package run-cli

help:
	@echo "Available commands:"
	@echo "  install    - Install Python deps (uv sync) + UI deps (pnpm install)"
	@echo "  test       - Run Python test suite"
	@echo "  shell      - ONE COMMAND: install+build UI, then run the tray shell (static, no hot reload)"
	@echo "  shell-dev  - Run tray shell in dev mode (Vite hot-reload + tauri dev)"
	@echo "  ...both build the GPU path by default; ./shell/dev.sh --no-default-features is CPU-only"
	@echo "  shell-ui   - Typecheck + build the panel UI only"
	@echo "  shell-test - Run the Rust shell test suite"
	@echo "  shell-package - Bundle an unsigned .dmg (needs a staged brain: scripts/build-brain.sh)"
	@echo "  run-cli    - Run the Python brain CLI chat"
	@echo "  lint       - Run linting"
	@echo "  format     - Format code"
	@echo "  clean      - Clean build artifacts"

install:
	uv sync
	pnpm --dir shell/ui install

test:
	uv run pytest

shell:
	./shell/dev.sh $(if $(features),--features $(strip $(features)))

shell-dev:
	pnpm --dir shell/ui install
	cd shell/src-tauri && npx --yes @tauri-apps/cli@2 dev $(if $(features),--features $(strip $(features)))

shell-ui:
	pnpm --dir shell/ui build

shell-test:
	cd shell/src-tauri && cargo test

shell-package:
	./scripts/package-shell.sh

run-cli:
	uv run nova

lint:
	uv run flake8 src/ tests/

format:
	uv run black src/ tests/

clean:
	rm -rf build/ dist/ *.egg-info
	find . -type f -name "*.pyc" -delete
	find . -type d -name "__pycache__" -delete
