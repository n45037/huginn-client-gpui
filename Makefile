# Huginn Client — the native, Discord-like desktop client for the Huginn network.
# Copyright (C) 2026 Artemii Fedotov (n45037)
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU Affero General Public License as published
# by the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.
#
# This program is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
# GNU Affero General Public License for more details.
#
# You should have received a copy of the GNU Affero General Public License
# along with this program.  If not, see <https://www.gnu.org/licenses/>.

SHELL := /bin/sh
CARGO ?= cargo
SPEC_SOURCE ?= ../protocol/dist/spec-snapshot

.PHONY: dev build test fmt lint check docs-check package sync-spec

dev:
	$(CARGO) run -p huginn-client

build:
	$(CARGO) build --workspace

test:
	$(CARGO) test --workspace

fmt:
	$(CARGO) fmt --all

lint:
	$(CARGO) fmt --all -- --check
	$(CARGO) clippy --workspace --all-targets -- -D warnings

check: lint test build

docs-check:
	$(CARGO) test -p huginn-client --test docs

package:
	./scripts/package.sh

sync-spec:
	./scripts/sync-spec.sh "$(SPEC_SOURCE)"
