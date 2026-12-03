NAME    := gdctl-gui
APP_ID  := io.github.dardourimohamed.GdctlGui
VERSION := $(shell sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
IMAGE   ?= gdctl-gui-dev
PREFIX  ?= /usr
DESTDIR ?=
DATADIR := $(DESTDIR)$(PREFIX)/share

.PHONY: all build release fmt fmt-check clippy test check container check-container \
        metainfo dist rpm deb appimage install uninstall clean

all: build

build:
	cargo build --locked

release:
	cargo build --release --locked

fmt:
	cargo fmt --all

fmt-check:
	cargo fmt --all -- --check

clippy:
	cargo clippy --all-targets --all-features -- -D warnings

test:
	cargo test --locked

check: fmt-check clippy test

# The development image the gate is really run in: it has the GTK and
# libadwaita development packages, and nothing else assumed.
container:
	podman build -t $(IMAGE) build/container

check-container: container
	podman run --rm -v $(CURDIR):/work:Z -w /work $(IMAGE) make check

metainfo: data/metainfo/$(APP_ID).xml

data/metainfo/$(APP_ID).xml: data/metainfo/$(APP_ID).xml.in Cargo.toml
	@mkdir -p data/metainfo
	sed -e 's|@VERSION@|$(VERSION)|g' -e 's|@DATE@|$(shell date +%Y-%m-%d)|g' $< > $@

# A tree the spec file can build from, at the exact commit tagged.
dist: $(NAME)-$(VERSION).tar.gz

$(NAME)-$(VERSION).tar.gz: metainfo
	rm -rf $(NAME)-$(VERSION) $@
	@if [ -d .git ]; then \
	  git archive --prefix=$(NAME)-$(VERSION)/ --format=tar HEAD | tar -x; \
	else \
	  mkdir -p $(NAME)-$(VERSION); \
	  tar -cf - --exclude=./target --exclude=./rpmbuild --exclude=./.omp \
	      --exclude=./$(NAME)-$(VERSION) --exclude=./$(NAME)-$(VERSION).tar.gz \
	      . | tar -xf - -C $(NAME)-$(VERSION); \
	fi
	cp -r data/metainfo $(NAME)-$(VERSION)/data/
	tar -czf $@ $(NAME)-$(VERSION)
	rm -rf $(NAME)-$(VERSION)

# _topdir inside the tree: the RPMs land next to the sources, where a container
# job can find them again.
rpm: dist
	rpmbuild --define "_topdir $(CURDIR)/rpmbuild" \
		--define "_sourcedir $(CURDIR)" -ba packaging/$(NAME).spec

deb: metainfo
	dpkg-buildpackage -us -uc -b

appimage: metainfo
	packaging/appimage/build.sh

install: release metainfo
	install -Dm755 target/release/$(NAME) $(DESTDIR)$(PREFIX)/bin/$(NAME)
	install -Dm644 data/$(APP_ID).desktop $(DATADIR)/applications/$(APP_ID).desktop
	install -Dm644 data/icons/$(APP_ID).svg \
		$(DATADIR)/icons/hicolor/scalable/apps/$(APP_ID).svg
	install -Dm644 data/metainfo/$(APP_ID).xml \
		$(DATADIR)/metainfo/$(APP_ID).metainfo.xml
	install -Dm644 LICENSE $(DATADIR)/doc/$(NAME)/LICENSE
	install -Dm644 README.md $(DATADIR)/doc/$(NAME)/README.md

uninstall:
	rm -f $(DESTDIR)$(PREFIX)/bin/$(NAME)
	rm -f $(DATADIR)/applications/$(APP_ID).desktop
	rm -f $(DATADIR)/icons/hicolor/scalable/apps/$(APP_ID).svg
	rm -f $(DATADIR)/metainfo/$(APP_ID).metainfo.xml
	rm -rf $(DATADIR)/doc/$(NAME)

clean:
	cargo clean
	rm -f data/metainfo/*.xml $(NAME)-*.tar.gz
