# oracle_register: build the guest, generate its IDL, deploy it.
#
#   make build                 the guest binary (needs the risc0 toolchain and Docker)
#   make idl                   oracle_register-idl.json, from oracle_register_core
#   make deploy FEE_PAYER=…    spel deploy, which records the address in spel.toml
#   make test                  the handler's unit tests

SHELL := /bin/bash
SPEL ?= spel
FEE_PAYER ?=

.PHONY: help build idl deploy test

help: ## Show this help
	@grep -E '^[a-z]+:.*## ' $(MAKEFILE_LIST) | sed -E 's/:.*## /\t/'

build: ## Build the guest binary
	cargo risczero build --manifest-path guest/Cargo.toml
	@echo "✅ guest/target/riscv32im-risc0-zkvm-elf/docker/oracle_register.bin"

idl: ## Generate the IDL from the core crate (spel.toml names everything)
	@# Into a temporary file first: the shell truncates the target before spel runs, so a failed
	@# generation would leave an empty IDL.
	$(SPEL) generate-idl > oracle_register-idl.json.tmp
	@mv oracle_register-idl.json.tmp oracle_register-idl.json
	@echo "✅ oracle_register-idl.json"

deploy: ## Deploy the guest; spel deploy records its address in spel.toml
	@test -n "$(FEE_PAYER)" || { echo "make deploy FEE_PAYER=<funded wallet account>"; exit 1; }
	$(SPEL) deploy --fee-payer $(FEE_PAYER)

test: ## Run the handler's unit tests
	cargo test
