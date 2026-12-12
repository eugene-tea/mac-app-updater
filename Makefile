CARGO ?= cargo

.PHONY: check

# The unit tests, clippy with and without the test hooks, and the documentation's links.
check:
	$(CARGO) test
	$(CARGO) clippy --all-targets -- -D warnings
	$(CARGO) clippy --all-targets --features update-test -- -D warnings
	RUSTDOCFLAGS="-D warnings" $(CARGO) doc --no-deps
