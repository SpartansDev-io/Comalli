SUPPRESSIONS := swiftlint:disable|\#!?\[(allow|expect)\(
XCODEBUILD := xcodebuild -quiet -project app/Comalli.xcodeproj -scheme Comalli \
	-destination 'platform=macOS,arch=arm64' -derivedDataPath build/DerivedData

# Ad hoc en local; release.yml pasa la huella del certificado de publicación.
SIGNING_IDENTITY ?= -

.PHONY: lint lint-suppressions lint-rust lint-swift format
.PHONY: test test-integration test-app xcframework project app release

lint: lint-suppressions lint-rust lint-swift

lint-suppressions:
	! grep -rnE '$(SUPPRESSIONS)' app/Sources app/Tests core/*/src core/*/tests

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
	cd core && cargo test --package tenamaztli --test '*' --locked -- --ignored --test-threads=1; \
		status=$$?; cd .. && docker compose down; exit $$status

xcframework:
	./scripts/build-xcframework.sh

project: xcframework
	xcodegen generate --quiet --spec app/project.yml

test-app: project
	$(XCODEBUILD) test

app: project
	$(XCODEBUILD) -configuration Release build
	rm -rf build/Comalli.app
	ditto build/DerivedData/Build/Products/Release/Comalli.app build/Comalli.app
	codesign --force --sign "$(SIGNING_IDENTITY)" build/Comalli.app
	codesign --verify --strict build/Comalli.app

release:
	./scripts/release.sh
