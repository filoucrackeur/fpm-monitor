# Build and install fpm-monitor.
#
#   make            build the release binary
#   make install    install it to $(PREFIX)/bin (default /usr/local/bin)
#   make uninstall  remove it
#
# On systems where /usr/local is not writable, run:
#   sudo make install
#
# On macOS with Homebrew, use the Homebrew prefix:
#   sudo make install PREFIX=$(brew --prefix)
#
# Package maintainers can stage the install with DESTDIR:
#   make install DESTDIR=/tmp/pkg PREFIX=/usr

PREFIX ?= /usr/local
BINDIR ?= $(PREFIX)/bin
DESTDIR ?=
CARGO ?= cargo
INSTALL ?= install

BIN := target/release/fpm-monitor

.PHONY: all build install uninstall clean

all: build

build:
	$(CARGO) build --release --locked

install: build
	$(INSTALL) -d "$(DESTDIR)$(BINDIR)"
	$(INSTALL) -m 0755 "$(BIN)" "$(DESTDIR)$(BINDIR)/fpm-monitor"

uninstall:
	rm -f "$(DESTDIR)$(BINDIR)/fpm-monitor"

clean:
	$(CARGO) clean
