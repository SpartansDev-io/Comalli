SUPPRESSIONS := swiftlint:disable|\#!?\[(allow|expect)\(

.PHONY: lint lint-suppressions lint-rust lint-swift format test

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
