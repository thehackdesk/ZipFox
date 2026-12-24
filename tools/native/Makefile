# Native companions for ZipFox: zipfox-sniff (C11) and zipfox-dupes (C++17).
# Binaries land in build/ and are not meant to be committed.

CC = cc
CXX = c++
CFLAGS = -O2 -Wall -Wextra -std=c11
CXXFLAGS = -O2 -Wall -Wextra -std=c++17 -pthread

BUILD_DIR ?= build
SNIFF = $(BUILD_DIR)/zipfox-sniff
DUPES = $(BUILD_DIR)/zipfox-dupes

.PHONY: all test clean

all: $(SNIFF) $(DUPES)

$(BUILD_DIR):
	mkdir -p $(BUILD_DIR)

$(SNIFF): zipfox-sniff.c | $(BUILD_DIR)
	$(CC) $(CFLAGS) -o $@ $<

$(DUPES): zipfox-dupes.cpp | $(BUILD_DIR)
	$(CXX) $(CXXFLAGS) -o $@ $<

test: all
	./test_native.sh

clean:
	rm -rf $(BUILD_DIR)
