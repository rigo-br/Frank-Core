%global app_id io.github.rigobr.FrankCore

# Fallbacks para ambientes que não definem estes macros (Fedora define).
%{!?_metainfodir:%global _metainfodir %{_datadir}/metainfo}
%{!?_licensedir:%global _licensedir %{_datadir}/licenses}

Name:           frank-core
Version:        27.3.8
Release:        1%{?dist}
Summary:        Gerenciamento gráfico de kernels para FrankOS

License:        GPL-3.0-or-later
URL:            https://github.com/rigo-br/Frank-Core
Source0:        %{name}-%{version}.tar.gz

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  gcc
BuildRequires:  pkgconf-pkg-config
BuildRequires:  gtk4-devel
BuildRequires:  libadwaita-devel
BuildRequires:  desktop-file-utils
Requires:       hicolor-icon-theme
Requires:       gtk4
Requires:       libadwaita >= 1.5
Requires:       ca-certificates
Requires:       gnupg2
Requires:       curl
%if 0%{?fedora} >= 41
Recommends:     polkit, dnf5-plugins
%else
Recommends:     polkit, dnf-plugins-core
%endif

%description
Frank Core é o módulo de gerenciamento de kernels do ecossistema FrankOS.

Ele lista os kernels instalados, mostra o kernel em execução e o padrão do
bootloader, procura atualizações, permite baixar seus pacotes e instalar kernels
alternativos (XanMod, Liquorix, backports do Debian e CachyOS).

A remoção verifica o kernel em execução, o padrão do bootloader, os kernels
de reserva e os metapacotes. Quando não é possível confirmar a segurança,
a operação é bloqueada; não há opção para contornar essa proteção.

Suporte a Fedora, Debian, Ubuntu e Linux Mint; desktops GNOME, KDE Plasma e Cinnamon.

%prep
%autosetup -n %{name}-%{version}

%build
unset CARGO_TARGET_DIR
cargo build --release --locked

%install
install -Dpm0755 target/release/%{name} %{buildroot}%{_bindir}/%{name}
install -Dpm0644 data/%{app_id}.desktop \
    %{buildroot}%{_datadir}/applications/%{app_id}.desktop
install -Dpm0644 data/%{app_id}.png \
    %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/%{app_id}.png
install -Dpm0644 data/%{app_id}.metainfo.xml \
    %{buildroot}%{_metainfodir}/%{app_id}.metainfo.xml
install -Dpm0644 LICENSE %{buildroot}%{_licensedir}/%{name}/LICENSE

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/%{app_id}.desktop
unset CARGO_TARGET_DIR
cargo test --release --locked

%files
%license %{_licensedir}/%{name}/LICENSE
%{_bindir}/%{name}
%{_datadir}/applications/%{app_id}.desktop
%{_datadir}/icons/hicolor/256x256/apps/%{app_id}.png
%{_metainfodir}/%{app_id}.metainfo.xml

%changelog
* Wed Dec 30 2026 Rigo <rigo-br@users.noreply.github.com> - 27.3.8-1
- Corrige a formatação que fazia o CI falhar.

* Wed Dec 30 2026 Rigo <rigo-br@users.noreply.github.com> - 27.3.7-1
- Corrige a detecção de GCC e a resolução de Cargo instalado via rustup no builder RPM.
- Preserva RPMs anteriores quando uma nova compilação falha e só remove artefatos antigos após o novo conjunto ser publicado. Confere Cargo.lock e release AppStream antes do build.
- Valida a versão do binário DEB e publica o pacote por substituição atômica.
- Alinha a detecção do desktop à precedência das variáveis XDG e amplia a matriz de CI.

* Wed Dec 30 2026 Rigo <rigo-br@users.noreply.github.com> - 27.3.6-1
- Bloqueia kernels x86-64-v3 em processadores sem suporte.
- Corrige a formatação do código e o histórico do metainfo.

* Wed Dec 30 2026 Rigo <rigo-br@users.noreply.github.com> - 27.3.5-1
- Corrige a detecção do DNF5 e instala dependências de build ausentes em uma única transação.
- Recomenda o plugin COPR do DNF5 para os atalhos de kernels alternativos no Fedora 45.
* Wed Dec 30 2026 Rigo <rigo-br@users.noreply.github.com> - 27.3.4-1
- Detecta rpm-build ausente e oferece instalação via DNF antes do build RPM.

* Wed Dec 30 2026 Rigo <rigo-br@users.noreply.github.com> - 27.3.3-1
- Corrige o repositório Liquorix usado em Ubuntu e Linux Mint; Debian mantém o endpoint Debian.
- Melhora o diagnóstico quando o build RPM não encontra o pacote rpm-build.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.3.2-1
- Impede downloads duplicados durante operações privilegiadas e exige nova consulta após sucesso.
- Organiza os blocos de capacidades e o callback de download; remove assertion duplicada e corrige documentação/histórico.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.3.1-1
- Corrige três erros de compilação identificados no primeiro build 27.3.0.
- Remove imports não utilizados após a modularização e corrige o contexto dos diálogos de confirmação.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.3.0-1
- Organiza a lógica em módulos dedicados para versões, capacidades, parsers, inventários e testes.
- Corrige a distinção Debian stable/testing para não tratar Forky 14 como estável.
- Separa diagnósticos e páginas da interface em módulos próprios.
- Atualiza o gerador de traduções para percorrer os subdiretórios de src/.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.2.9-1
- Remove o backend Arch e os comandos pacman, parsers de kernels e detecção de fontes AUR.
- Simplifica as ações de atualização para baixar pacotes sem atualizar o sistema inteiro.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.2.8-1
- Remove capacidade de busca de instalação sem uso e simplifica a detecção de distribuição.
- Corrige o nome da constante compartilhada de keyrings APT e limpa referências redundantes.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.2.7-1
- Corrige parsers de kernels Debian/Fedora e o reconhecimento do kernel padrão no GRUB.
- Evita callbacks de refresh obsoletos e bloqueia cliques repetidos durante operações assíncronas.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.2.6-1
- Endurece a leitura do kernel padrão Debian e exclui pacotes dbgsym do inventário.
- Inclui kernels unsigned na busca APT e exige correspondência exata de versão no GRUB.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.2.5-1
- Torna a detecção de GNOME, KDE Plasma e Cinnamon estrita e valida aliases XDG.
- Declara dependências GTK 4/libadwaita no RPM e otimiza o perfil release.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.2.4-1
- Delimita as distribuições suportadas e detecta GNOME, KDE Plasma e Cinnamon.
- Corrige erro de empréstimo E0505 na seleção NEVRA de pacotes RPM.
- Remove warnings Rust de import não utilizado e mutabilidade desnecessária.
- Orienta iniciar os scripts de build com bash no terminal já aberto, sem execução por duplo clique.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.2.3-1
- Corrige o erro E0505 em removal_candidates e remove warnings Rust de imports/mutabilidade.
- Mantém a execução dos scripts de desenvolvimento e empacotamento no terminal atual.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.2.2-1
- Localiza gdk-pixbuf-query-loaders pelo pkg-config e pelo diretório multiarch do Debian.
- Torna frank-appimage.sh um helper interno e atualiza o fluxo AppImage no Debian.
- Mantém saída UTF-8 em ambientes com locale de terminal incompleto.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.2.1-1
- Mantém o diagnóstico de falhas de build visível e pausa o terminal interativo antes de encerrar.
- Registra a saída do run.sh em ~/.local/state/frank-core para facilitar a análise de falhas.
- Usa o terminal atual; remove substituições de processo que podiam encerrar a sessão sem executar o tratamento de erro.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.2.0-1
- Endurece a identidade NEVRA/epoch dos pacotes Fedora (DNF4/DNF5) e verifica efeitos da remoção.
- Remove o bypass de remoção forçada e bloqueia ações após timeout de transação.
- Valida SHA-256 das ferramentas/runtime AppImage e deixa explícitos limites de rollback.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.1.9-1
- Corrige a formatação Rust em src/distro.rs.
- Não altera o comportamento funcional em relação à versão 27.1.8.

* Tue Dec 29 2026 Rigo <rigo-br@users.noreply.github.com> - 27.1.7-1
- Adiciona build DEB nativo e melhora a montagem do AppImage.
- Atualiza a documentação para Debian 13 e versões posteriores.

* Mon Dec 21 2026 Rigo <rigo-br@users.noreply.github.com> - 27.1.6-1
- Usa resultado tipado para identificar bloqueios de segurança, sem analisar o texto da mensagem.
- Alinha a documentação e os metadados à política de remoção forçada confirmada pelo administrador.

* Mon Dec 21 2026 Rigo <rigo-br@users.noreply.github.com> - 27.1.5-1
- Explica a recusa de remoção de kernels e adiciona uma exceção explícita com confirmação destrutiva.

* Mon Dec 21 2026 Rigo <rigo-br@users.noreply.github.com> - 27.1.4-1
- Bloqueia a remoção quando não é possível verificar o kernel padrão ou os metapacotes Debian.
- Remove mascaramento de falhas na leitura do GRUB.

* Mon Dec 21 2026 Rigo <rigo-br@users.noreply.github.com> - 27.1.3-1
- Corrige codinome de derivadas Ubuntu/Debian (Linux Mint e LMDE), rollback do chaveiro GPG e detecção de atualizações do XanMod e do checkupdates no Arch.
- Torna parsers de os-release, .repo, sources.list e deb822 mais robustos e melhora as dependências de build para Linux Mint.
- Adiciona Recommends: polkit e alinha listas de distros entre código e scripts.

* Thu Dec 03 2026 Rigo <rigo-br@users.noreply.github.com> - 27.1.2-1
- A aba Instalar esconde kernels que já estão instalados (dnf5/apt).
- Remove widget duplicado de copiar detalhes.

* Thu Dec 03 2026 Rigo <rigo-br@users.noreply.github.com> - 27.1.1-1
- Remove a integração PsyCachy (build comunitário do CachyOS para Ubuntu).
- Revisão: remove código e traduções que ficaram sem uso.

* Thu Dec 03 2026 Rigo <rigo-br@users.noreply.github.com> - 27.1.0-1
- Primeiro empacotamento do Frank Core (adaptado do Monolito Core).
