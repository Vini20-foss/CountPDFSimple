PREFIX ?= $(HOME)/.local
# Onde o cps-render é instalado; fixado no binário do cps (CPS_LIBEXECDIR) para que pacotes
# (/usr/libexec, /app/libexec no Flatpak) sejam achados. DESTDIR não entra: é só a raiz de montagem.
LIBEXECDIR ?= $(PREFIX)/libexec/countpdfsimple
CARGO ?= cargo
DENY ?= $(HOME)/.cargo/bin/cargo-deny
AUDIT ?= $(HOME)/.cargo/bin/cargo-audit
MUTANTS ?= $(HOME)/.cargo/bin/cargo-mutants
GEIGER ?= $(HOME)/.cargo/bin/cargo-geiger
RSVG ?= rsvg-convert
# Spec freedesktop de ícones §7: o mínimo é PNG 48x48 em hicolor; SVG em scalable é opcional.
# PNG em tamanhos fixos + SVG funciona igual em KDE, GNOME, COSMIC e outros.
ICONE_TAMANHOS := 16 22 24 32 48 64 128 256 512
ICONE := org.countpdfsimple.CPS
# Voz interna do Linux (camada 2, docs/opencode/plano-voz-camada2.md). Com VOZ=1 o install também
# compila o cps-voz (precisa do motor de scripts/voz/construir-espeak.sh) e instala a base da voz
# (núcleo + pt + en, de scripts/voz/empacotar-idiomas.sh); `make voz` gera os dois. Sem VOZ=1
# fica como antes: só a voz do sistema (speech-dispatcher).
VOZ ?= 0
VOZ_BASE ?= target/voz-pacotes/base/espeak-ng-data
VOZ_UCD ?= target/espeak-ng/fonte/COPYING.UCD
VOZ_DESTINO = $(PREFIX)/share/countpdfsimple/voz/espeak-ng-data

.PHONY: check fmt clippy test audit deny mutants no-poppler voz install uninstall security unsafe-audit miri fuzz manual

check: fmt clippy test audit deny no-poppler

fmt:
	$(CARGO) fmt --all --check

clippy:
	$(CARGO) clippy --all-targets -- -D warnings

test:
	$(CARGO) test

audit:
	$(AUDIT) audit

deny:
	$(DENY) check

mutants:
	$(MUTANTS) mutants -p protocolo -p transporte -p render --timeout 60

no-poppler:
	$(CARGO) build -p gui
	@if ldd target/debug/cps | grep -qi poppler; then \
		echo "FALHA: cps linka poppler"; exit 1; \
	else \
		echo "ok: cps não linka poppler"; \
	fi

# Motor espeak-ng (só se ainda não compilado) e base + pacotes de idioma conferidos contra o
# manifesto. Só Linux; precisa de git, cmake e um compilador C/C++.
voz:
	test -f target/espeak-ng/lib/libespeak-ng.a || scripts/voz/construir-espeak.sh
	scripts/voz/empacotar-idiomas.sh

install:
	CPS_LIBEXECDIR=$(LIBEXECDIR) $(CARGO) build --release
	install -Dm755 target/release/cps $(DESTDIR)$(PREFIX)/bin/cps
	install -Dm755 target/release/cps-render $(DESTDIR)$(LIBEXECDIR)/cps-render
ifeq ($(VOZ),1)
	@test -f $(VOZ_BASE)/phontab || { echo "FALHA: base da voz ausente em $(VOZ_BASE); rode make voz"; exit 1; }
	$(CARGO) build --release -p voz --features motor --bin cps-voz
	install -Dm755 target/release/cps-voz $(DESTDIR)$(LIBEXECDIR)/cps-voz
	rm -rf $(DESTDIR)$(VOZ_DESTINO)
	cd $(VOZ_BASE) && find . -type f | sort | while read -r f; do \
		install -Dm644 "$$f" "$(DESTDIR)$(VOZ_DESTINO)/$$f" || exit 1; \
	done
	install -Dm644 dados/voz/CREDITOS.txt $(DESTDIR)$(PREFIX)/share/countpdfsimple/voz/CREDITOS.txt
	install -Dm644 $(VOZ_UCD) $(DESTDIR)$(PREFIX)/share/countpdfsimple/voz/COPYING.UCD
endif
	install -d $(DESTDIR)$(PREFIX)/share/applications
	sed -e 's|^Exec=cps|Exec=$(PREFIX)/bin/cps|' -e 's|^TryExec=cps|TryExec=$(PREFIX)/bin/cps|' dados/org.countpdfsimple.CPS.desktop > $(DESTDIR)$(PREFIX)/share/applications/org.countpdfsimple.CPS.desktop
	chmod 644 $(DESTDIR)$(PREFIX)/share/applications/org.countpdfsimple.CPS.desktop
	install -Dm644 dados/$(ICONE).svg $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps/$(ICONE).svg
	install -Dm644 dados/$(ICONE).metainfo.xml $(DESTDIR)$(PREFIX)/share/metainfo/$(ICONE).metainfo.xml
	@command -v $(RSVG) >/dev/null || { echo "FALHA: $(RSVG) ausente (pacote librsvg2-bin/librsvg)"; exit 1; }
	for t in $(ICONE_TAMANHOS); do \
		install -d $(DESTDIR)$(PREFIX)/share/icons/hicolor/$${t}x$${t}/apps && \
		$(RSVG) -w $$t -h $$t dados/$(ICONE).svg -o $(DESTDIR)$(PREFIX)/share/icons/hicolor/$${t}x$${t}/apps/$(ICONE).png && \
		chmod 644 $(DESTDIR)$(PREFIX)/share/icons/hicolor/$${t}x$${t}/apps/$(ICONE).png || exit 1; \
	done
	@# Caches só numa instalação direta: num pacote (DESTDIR) quem os gera é o gerenciador de
	@# pacotes, e um cache dentro do pacote conflita com o do sistema (intent.cache no Arch).
	@if [ -z "$(DESTDIR)" ]; then \
		update-desktop-database $(PREFIX)/share/applications 2>/dev/null || :; \
		gtk-update-icon-cache -q -f -t $(PREFIX)/share/icons/hicolor 2>/dev/null || :; \
	fi
	@echo "instalado em $(PREFIX). PDF padrão: xdg-mime default org.countpdfsimple.CPS.desktop application/pdf"

uninstall:
	rm -f $(DESTDIR)$(PREFIX)/bin/cps
	rm -f $(DESTDIR)$(LIBEXECDIR)/cps-render $(DESTDIR)$(LIBEXECDIR)/cps-voz
	rm -rf $(DESTDIR)$(PREFIX)/share/countpdfsimple/voz
	rm -f $(DESTDIR)$(PREFIX)/share/applications/org.countpdfsimple.CPS.desktop
	rm -f $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps/$(ICONE).svg
	rm -f $(DESTDIR)$(PREFIX)/share/metainfo/$(ICONE).metainfo.xml
	for t in $(ICONE_TAMANHOS); do rm -f $(DESTDIR)$(PREFIX)/share/icons/hicolor/$${t}x$${t}/apps/$(ICONE).png; done

security: audit deny

# Inventário, não portão: o geiger sai com código 2 quando há crates com unsafe (esperado:
# libc/syscalls/FFI). Leia o relatório; `security` cobre audit + deny.
# Compila o manual e só então confere links e âncoras (ler HTML velho dá PASS falso, EP-CPS-32).
manual:
	mdbook build docs/manual
	python3 scripts/verificar_links_manual.py

unsafe-audit:
	$(GEIGER) --manifest-path $(CURDIR)/crates/render/Cargo.toml || test $$? -eq 2

# Miri: só crates sem FFI/syscalls; os testes de proptest ficam de fora por tempo.
miri:
	$(CARGO) +nightly miri test -p protocolo --lib -- --skip proptests::

# Campanha pesada: sempre pelo executor, com TMPDIR no disco separado.
fuzz:
	scripts/pesado.sh env RUSTUP_TOOLCHAIN=nightly $(HOME)/.cargo/bin/cargo-fuzz run -s none decodificador -- -max_total_time=600
