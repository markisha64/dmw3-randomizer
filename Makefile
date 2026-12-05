CARGO ?= cargo

# The release CMake preset writes here; the randomizer also looks in mkpsxiso/build.
MKPSXISO_DIR := $(firstword $(wildcard mkpsxiso/build/Release mkpsxiso/build))
ifneq ($(MKPSXISO_DIR),)
export PATH := $(CURDIR)/$(MKPSXISO_DIR):$(PATH)
endif

# Optional local settings, e.g. ROM_PAL=/path/to/pal.bin. See roms.env.example.
-include roms.env

SEEDS ?= 1,2,3
ROM_SEEDS ?= $(SEEDS)
export ROM_PAL ROM_NTSCUS ROM_NTSCJP ROM_PRESET ROM_SEEDS

.PHONY: check build test roms

check:
	$(CARGO) check --locked

build:
	$(CARGO) build --release --locked

test roms:
	$(CARGO) test --release --locked --test roms -- --ignored --nocapture
