# Empacotamento — Frank Core

Esta pasta contém os builds nativos RPM (Fedora) e DEB (Debian/Ubuntu). Os dois
formatos distribuem o binário compilado e os recursos do aplicativo, sem exigir
o código-fonte no computador do usuário.

## Arquivos

| Arquivo | O que é |
| --- | --- |
| `frank-core.spec` | Spec RPM (Fedora, Rust + GTK 4 + libadwaita) |
| `build-rpm.sh` | Cria o tarball limpo e chama o `rpmbuild` |
| `build-deb.sh` | Compila e gera o pacote DEB nativo (Debian/Ubuntu) |
| `dist/` | Saída dos pacotes (gerada, não versionar) |
| `.rpmbuild.*/` | Árvore temporária isolada do `rpmbuild` (removida ao terminar) |
| `.deb-build.*/` | Área temporária isolada de montagem do DEB (removida ao terminar) |

## Dependências de build

O script `build-rpm.sh` detecta as dependências ausentes e, no Fedora, oferece
instalá-las em uma única transação, preferindo `dnf5` quando disponível e usando
`dnf` como fallback. Também inclui `CARGO_HOME/bin` no PATH para encontrar Rust
instalado por rustup. Para instalação manual:

```bash
sudo dnf5 install rpm-build cargo rust gcc pkgconf-pkg-config \
    gtk4-devel libadwaita-devel desktop-file-utils
# Em sistemas sem o comando dnf5, use `sudo dnf install ...`.
```

## Gerar os pacotes

```bash
bash ./packaging/build-rpm.sh          # RPM binário + SRPM
bash ./packaging/build-rpm.sh --srpm   # só o SRPM
bash ./packaging/build-rpm.sh --yes     # instala todas as dependências de build ausentes sem perguntar
```

Os arquivos saem em `packaging/dist/`:

```
frank-core-27.3.8-1.fcXX.x86_64.rpm
frank-core-27.3.8-1.fcXX.src.rpm
```

Instalar/testar localmente:

```bash
sudo dnf5 install ./packaging/dist/frank-core-27.3.8-1.*.x86_64.rpm
# Use `dnf` se o comando `dnf5` não existir.
frank-core --version
```

Remover:

```bash
sudo dnf remove frank-core
```

No Fedora 41+ o RPM também recomenda `dnf5-plugins`, que fornece o comando
`dnf copr` usado pelos atalhos CachyOS e Vanilla Stable. Em versões anteriores,
a recomendação é `dnf-plugins-core`.

## O que o pacote instala

| Caminho | Conteúdo |
| --- | --- |
| `%{_bindir}/frank-core` | Binário |
| `%{_datadir}/applications/io.github.rigobr.FrankCore.desktop` | Entrada de menu |
| `%{_datadir}/icons/hicolor/256x256/apps/io.github.rigobr.FrankCore.png` | Ícone |
| `%{_metainfodir}/io.github.rigobr.FrankCore.metainfo.xml` | Metadados AppStream |
| `%{_licensedir}/frank-core/LICENSE` | Licença GPL-3.0 |

## Antes de publicar no repositório Frank

1. Ajuste `URL:` no spec para o endereço real do repositório.
2. Ajuste o e-mail do `%changelog` se necessário.
3. Para builds no Koji/mock (sem rede), o `cargo build` precisa de crates
   vendorizados. O caminho recomendado é migrar o spec para os macros do
   Fedora (`%cargo_generate_buildrequires`, `%cargo_build`, `%cargo_install`)
   e publicar as crates como pacotes `rust-*`, ou usar `cargo vendor` no
   `%prep` com o vendor incluído no tarball.
4. Assine o RPM com a chave do repositório Frank antes de publicar.

## Versão

A versão vem de `Cargo.toml` e aparece em dois lugares no spec (`Version:` e
no `%changelog`). Ao subir a versão, atualize também:

- `Cargo.toml` e `Cargo.lock`;
- `packaging/frank-core.spec` (Version + entrada de changelog);
- `data/io.github.rigobr.FrankCore.metainfo.xml` (`<release>`);
- o título de versão em `CHANGELOG.md`.

## Pacote DEB — Debian 13 e posteriores

O pacote é gerado com `dpkg-deb` e usa as bibliotecas GTK/libadwaita do sistema.
O build requer Rust 1.83+, GTK 4, libadwaita 1.5+, `dpkg-dev` e as ferramentas
usuais de compilação. No Debian 13, as versões dos pacotes oficiais atendem aos
requisitos mínimos.

```bash
sudo apt install build-essential cargo rustc pkg-config libgtk-4-dev libadwaita-1-dev dpkg-dev binutils desktop-file-utils
bash ./packaging/build-deb.sh
```

Para preservar a compatibilidade com Debian 13, o build nativo recusa glibc 2.42 ou mais nova: compile em Debian 13 (Trixie), que usa a base glibc 2.41. A variável `FRANK_ALLOW_NEWER_GLIBC=1` ignora o bloqueio, mas o pacote resultante deixa de ter compatibilidade com Debian 13 garantida.

O build DEB compartilha o diretório padrão usado por `run.sh` e `frank-appimage.sh`:
`${XDG_CACHE_HOME:-$HOME/.cache}/frank/target/release/frank-core`.
O builder confere `frank-core --version` antes de empacotar. Portanto, `--no-build`
só aceita o binário cuja versão corresponde exatamente à versão do `Cargo.toml`.
Para reutilizar um build feito com outro diretório, informe o mesmo `CARGO_TARGET_DIR`:

```bash
CARGO_TARGET_DIR=/caminho/do/target bash ./packaging/build-deb.sh --no-build
```

O pacote sai em `packaging/dist/frank-core_<versão>_<arquitetura>.deb` e pode
ser instalado/removido pelo APT:

```bash
sudo apt install ./packaging/dist/frank-core_*.deb
sudo apt remove frank-core
```

O alvo de runtime é Debian 13 (Trixie) ou mais recente, além de Ubuntu e
sistemas derivados que forneçam GTK 4 e libadwaita 1.5 ou mais recente.
