SUPPRESSIONS := swiftlint:disable|\#!?\[(allow|expect)\(

.PHONY: lint lint-suppressions lint-rust lint-swift format test test-integration

lint: lint-suppressions lint-rust lint-swift

lint-suppressions:
	! grep -rnE '$(SUPPRESSIONS)' app/Sources core/*/src

lint-rust:
	cd core && cargo fmt --all --check
	cd core && cargo clippy --workspace --all-targets --locked -- -D warnings

lint-swift:
	swiftlint lint --strict --quiet

format:
	cd core && cargo fmt --all

test:
	cd core && cargo test --workspace --locked

test-integration:
	docker compose up --detach --wait
	cd core && cargo test --package tenamaztli --test integration --locked -- --ignored --test-threads=1; \
		status=$$?; cd .. && docker compose down; exit $$status
