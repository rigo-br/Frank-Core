## 27.3.8

- **CI:** aplica `cargo fmt` em `src/desktop.rs`.

## 27.3.7

- **Fedora/RPM:** prioriza `dnf5` quando disponível, exige o GCC declarado no spec e verifica novamente todas as ferramentas após a instalação das dependências.
- **Rustup:** centraliza a inclusão de `CARGO_HOME/bin` no PATH e aplica o mesmo comportamento aos builders DEB/RPM, `run.sh` e AppImage.
- **RPM:** usa diretório temporário isolado, testa o build sem pré-instalar `rpm-build` no CI e preserva os RPMs anteriores quando uma compilação falha e só remove artefatos antigos após publicar o conjunto novo com sucesso. Confere também Cargo.lock, spec e release AppStream antes de empacotar.
- **DEB:** valida `frank-core --version` antes de empacotar, impedindo que `--no-build` produza um pacote com binário antigo; a publicação do artefato passa a ser atômica e os DEBs antigos só são removidos após a geração bem-sucedida.
- **Desktop:** respeita a precedência `XDG_CURRENT_DESKTOP`, `XDG_SESSION_DESKTOP` e `DESKTOP_SESSION`; flags específicas só são fallback e conflitos não são resolvidos arbitrariamente.
- **CI:** adiciona Debian testing (Forky) e Ubuntu 26.04, testa a recuperação de `rpm-build` no Fedora 45 e gera DEB sobre a base Debian 13.

## 27.3.6
- **CPU:** bloqueia XanMod x64v3 e CachyOS (exceto LTS e server) em processadores sem x86-64-v3, nos botões e na busca de pacotes.
- **CI:** aplica `cargo fmt` e corrige avisos do Clippy.
- **Metainfo:** adiciona a versão 27.3.4 que faltava.

## 27.3.5
- **Fedora/compilação RPM:** o bootstrap agora detecta `dnf` ou `dnf5` e instala, em uma única transação, todas as dependências de build ausentes (`rpm-build`, Rust/Cargo, GCC, pkg-config, GTK 4, libadwaita e desktop-file-utils). Faz validação pós-instalação e da versão mínima de libadwaita antes de iniciar o `rpmbuild`.
- **Fedora/DNF5:** o RPM recomenda `dnf5-plugins` no Fedora 41+ (ou `dnf-plugins-core` em versões anteriores), necessário para os atalhos COPR de CachyOS e Vanilla Stable. A ação agora informa explicitamente quando o comando COPR não está disponível.
- **CI:** prepara a matriz para validar Fedora 45 e as dependências do empacotamento RPM.

## 27.3.4
- **Fedora/empacotamento:** `build-rpm.sh` agora detecta `rpm-build` ausente e oferece instalá-lo via DNF antes de compilar; `--yes` permite instalação sem prompt.
- Mantém a instalação explícita e restrita à dependência de build necessária para gerar RPM/SRPM.

## 27.3.3

- **Liquorix/Ubuntu:** corrige o destino do repositório. Debian usa `https://liquorix.net/debian`; Ubuntu e Linux Mint usam `https://liquorix.net/ubuntu`, mantendo o codinome da base detectado pelo sistema.
- **Testes:** adiciona regressões para Ubuntu 26.04 (`resolute`) e para o mapeamento de Linux Mint ao repositório Ubuntu.
- **Fedora/empacotamento:** deixa explícito que o build RPM foi executado, mas requer o pacote de desenvolvimento `rpm-build` (`rpmbuild`); o script continua sem instalar dependências do sistema automaticamente.

## 27.3.2

- **Atualizações:** desabilita `Download updates` e `Look for updates` durante o download privilegiado, evitando transações duplicadas na mesma sessão `pkexec`.
- Após download bem-sucedido, exige nova consulta antes de outro download; em falha, mantém a opção de tentar novamente.
- **Interface:** reorganiza as listas de capacidades e o callback de download para deixar explícito o estado dos controles durante a operação.
- **Limpeza:** remove assertion duplicada em `distro.rs` e atualiza a descrição dos módulos no README.
- **Empacotamento:** restaura a entrada histórica 27.2.3 no changelog do RPM.

## 27.3.1

- Corrige a importação de `Orientation` na página de atualizações.
- Corrige os empréstimos de `Ctx` nos diálogos de definição e remoção do kernel padrão.
- Remove imports não utilizados introduzidos pela modularização.
- Mantém o histórico e a numeração da versão 27.3.0.

## 27.3.0

- **Lógica:** separa comparação de versões, capacidades por distribuição, parsers e inventários de pacotes em módulos próprios; transfere os testes e o `FakeFs` para módulos dedicados.
- **Debian:** corrige a classificação de stable/testing. `VERSION_ID=14` não basta para tratar Forky como estável; a detecção exige codinome e versão correspondentes a uma release estável suportada.
- **Interface:** separa diagnósticos e as páginas Fontes, Atualizações e Instalação em módulos próprios, reduzindo a concentração de responsabilidades em `main.rs`.
- **Compatibilidade interna:** preserva as funções consumidas por `system.rs` e pela interface por meio de reexportações, sem alterar as regras de parsing e remoção.
- **Traduções:** o gerador passa a percorrer subdiretórios de `src/`, garantindo que textos movidos para módulos internos continuem validados e compilados na tabela de traduções.

## 27.2.9

- Remove o backend Arch, que estava fora do escopo suportado desde a restrição a Fedora, Debian, Ubuntu e Linux Mint.
- Remove consultas e comandos `pacman`, parsers de pacotes Arch, leitura de padrões em systemd-boot/rEFInd/Limine e detecção de fontes AUR.
- Simplifica a interface de atualizações: a ação agora é explicitamente baixar pacotes, sem caminhos que atualizavam o sistema inteiro.
- Simplifica a API de leitura de fontes, removendo a dependência de detecção de auxiliares AUR.
- Remove testes e traduções exclusivos do backend removido; mantém as referências históricas no changelog como documentação das versões antigas.

## 27.2.8

- Remove `Capabilities::search_install`, que era preenchido mas não consumido pela interface.
- Simplifica a detecção de distribuição: `Distro::family()` e `Distro::backend()` não recebem mais uma função de busca de binários que não influenciava o resultado.
- Renomeia `XANMOD_KEYRING_DIR` para `APT_KEYRINGS_DIR`, refletindo que o diretório compartilhado também é usado pelo instalador Liquorix.
- Remove referências duplicadas desnecessárias ao contexto nos diálogos de confirmação e atualiza comentários obsoletos da camada de sistema.

## 27.2.7

- **Fedora:** corrige a expectativa do teste de busca para corresponder à consulta DNF, que não solicita epoch.
- **Debian/Ubuntu:** exclui pacotes `-dbg` e `-dbgsym` do inventário de kernels inicializáveis, inclusive nomes com arquitetura explícita.
- **GRUB Debian:** limita a captura da versão para não incorporar `-advanced-<id>` ao kernel padrão identificado.
- **Estado da interface:** callbacks de refresh antigos são descartados por geração; mensagens de erro são limpas após uma leitura bem-sucedida e o erro de remoção não sobrescreve o motivo da política.
- **Operações assíncronas:** bloqueia consultas repetidas de atualizações e desabilita os controles de leitura/instalação enquanto as operações correspondentes estão em execução.
- **Interface:** remove bloco vazio e corrige o fluxo de feedback da consulta de kernels instalados.

## 27.2.6

- **Segurança de remoção:** `parse_default_debian()` agora falha fechado quando `saved_entry` não contém uma versão reconhecível; não trata mais nomes como `Ubuntu` como se fossem kernels. O parser também reconhece versões Debian com sufixo `+debN`.
- **Inventário Debian/Ubuntu:** exclui pacotes `-dbgsym` da lista de kernels inicializáveis e bloqueia a remoção se a consulta completa de pacotes for truncada.
- **Busca APT:** inclui kernels `linux-image-unsigned-*` na consulta de pacotes disponíveis.
- **GRUB:** a seleção do kernel padrão compara a versão como token completo; `6.12.1` não seleciona `6.12.10`.
- **Interface:** substitui polling contínuo em idle por verificação temporizada de 50 ms na entrega de tarefas em segundo plano.
- **Testes:** adiciona regressões para kernel padrão inválido e pacotes de depuração.

## 27.2.5

- Torna a detecção dos desktops estrita: aceita identificadores XDG conhecidos, ignora valores vazios e não classifica sessões por substring.
- Valida os valores das variáveis específicas KDE/Cinnamon em vez de considerar apenas sua existência.
- Declara GTK 4 e libadwaita 1.5+ como dependências explícitas do RPM.
- Ativa LTO thin, um codegen unit e strip no perfil release para reduzir tamanho e melhorar otimização do binário.

## 27.2.4

- Delimita o suporte a Fedora, Debian, Ubuntu e Linux Mint; distribuições fora da lista deixam de ser identificadas como compatíveis apenas por terem DNF/APT/Pacman instalados.
- Adiciona detecção independente de GNOME, KDE Plasma e Cinnamon, exibida na aba Sobre.
- Atualiza `run.sh`, o gerador AppImage, README, CI e empacotamento para refletir o escopo de suporte.
- Mantém a interface GTK 4 + libadwaita única, sem bifurcar a aplicação por ambiente gráfico.

# Changelog

## 27.2.3 — correção de compilação e execução em terminal único

- **Rust:** corrige o erro E0505 em `removal_candidates`: a epoch-âncora é copiada antes de consumir o inventário RPM, preservando a comparação exata de epoch.
- **Warnings:** remove o import `BufRead` e os `mut` desnecessários em `src/system.rs`.
- **Terminal:** remove a permissão de execução direta dos scripts de desenvolvimento e empacotamento. Eles devem ser iniciados com `bash` dentro do terminal já aberto; o GNOME Files não deve mais abrir um terminal separado ao executar `run.sh` por duplo clique.
- **Documentação:** atualiza exemplos para `bash ./run.sh` e `bash ./packaging/build-*.sh`.

## 27.2.2 — compatibilidade AppImage no Debian Forky e execução em terminal único

- **GDK Pixbuf:** localiza `gdk-pixbuf-query-loaders` pelo `gdk-pixbuf-2.0.pc` e pelo diretório multiarch (`/usr/lib/<multiarch>/gdk-pixbuf-2.0/`), criando um alias privado no cache de ferramentas para o plugin GTK.
- **Debian:** declara explicitamente os pacotes de desenvolvimento e runtime do GDK Pixbuf usados para resolver o executável no Debian 13/14 e derivados compatíveis.
- **Terminal:** `frank-appimage.sh` passa a ser um helper não executável para evitar que o GNOME Files o abra em um terminal separado por duplo clique; o entrypoint suportado é `bash ./run.sh --appimage`, que chama o helper com `bash` no terminal atual.
- **Locale:** os scripts usam `C.UTF-8` apenas quando o ambiente atual não é UTF-8, evitando saída APT com caracteres corrompidos.

## 27.2.1 — diagnóstico de build e terminal único

- **Build:** falhas de compilação agora preservam o código de saída, exibem a linha/comando que falhou e mantêm o terminal interativo aberto até Enter.
- **Logs:** `run.sh` grava a saída completa em `~/.local/state/frank-core/` e continua exibindo-a no mesmo terminal.
- **Execução:** remove `exec` dos caminhos de teste e AppImage para que o tratamento de erro do launcher não seja descartado quando o processo filho falhar.
- **Terminal:** os scripts usam o terminal que os iniciou e não chamam emuladores como Ptyxis ou GNOME Terminal; a saída é encaminhada com `tee`, sem abrir uma janela adicional.
- Aplica o mesmo tratamento de falha aos builders DEB, RPM e AppImage.

## 27.2.0 — segurança operacional e integridade de build

- **Fedora:** substitui a busca por prefixo/substring por seleção estruturada de NEVRA, usando allowlist dos componentes bootáveis e correspondência exata de epoch, versão, release e arquitetura. A remoção usa `dnf remove` com NEVRA completo, evitando o alias `remove-nevra` que foi retirado do DNF5.
- **Remoção:** elimina o caminho de remoção forçada da interface e do backend; serializa remoções concorrentes no processo e mantém falhas de inventário em bloqueio. A verificação pós-remoção falha fechado quando não consegue reler o estado.
- **RPM:** compara o inventário completo antes/depois da remoção, detecta pacotes-alvo que permaneceram e relata remoções adicionais inesperadas; inventários vazios, malformados ou truncados bloqueiam a operação. A lista visível de kernels consulta apenas pacotes `kernel*`.
- **Sessão privilegiada:** marcador de fim passa a ser validado como linha completa; saída é limitada incluindo delimitadores; timeout de uma transação de pacotes encerra a sessão e bloqueia novas ações, inclusive chamadas que estavam aguardando o lock, até reiniciar o app e verificar o gerenciador.
- **APT/rollback:** mantém erros de consulta distintos de lista vazia e esclarece que somente arquivos de configuração criados pela operação são restaurados; efeitos parciais de APT/dpkg podem permanecer.
- **AppImage:** fixa SHA-256 de linuxdeploy, appimagetool e runtime Type 2; passa o runtime fixo ao appimagetool. O plugin GTK permanece preso a commit imutável, mas sem digest upstream publicado.
- Atualiza descrições de instalação para não prometer remoção forçada ou rollback completo.
- Adiciona CI com Rustfmt, check/test e validação de metadados em Debian 13, Ubuntu 24.04, Fedora e Arch.

Versionamento do FrankOS: **AA.VV.CC** (ano . versão . correção); após a correção `.9`, incrementa-se a versão e reinicia-se a correção em `.0` (por exemplo, `27.1.9` → `27.2.0`).
O Frank Core é a adaptação do Monolito Core (antes Nexus Core); as entradas abaixo de 27.1.0
são o histórico herdado e mantêm os nomes antigos.

## 27.1.9 — formatação e qualidade de release

- Corrige os dois pontos de formatação Rust apontados na revisão independente, em `src/distro.rs`.
- Mantém o comportamento de detecção Debian: Debian Testing/Sid continuam reconhecidos pelo backend APT; a restrição a Debian estável numerado aplica-se somente aos recursos que dependem especificamente de backports/fontes do Debian estável.
- Registra a correção como nova versão para evitar substituir silenciosamente o arquivo 27.1.8 já distribuído.

## 27.1.8 — correções de build, GRUB e empacotamento

- **MSRV:** atualiza o requisito mínimo para Rust 1.83, compatível com `gtk4 0.10.3`, e valida rustc/Cargo nos scripts de build.
- **Builds:** usa `--locked` no `run.sh` e padroniza o diretório de saída entre execução, DEB e AppImage.
- **GRUB:** seleciona corretamente kernels dentro de submenus usando o caminho `submenu>entrada`; adiciona teste de regressão.
- **AppImage:** fixa versões/revisão das ferramentas, valida formato/estrutura dos arquivos e instala os utilitários necessários para GTK introspection, GDK Pixbuf, librsvg e schemas. `--thin` agora baixa apenas o `appimagetool` e não exige dependências do plugin GTK; a validação opcional do `.desktop` ocorre após definir `have()`.
- **RPM/SRPM:** valida o MSRV, verifica a versão do spec contra o Cargo.toml e exclui os temporários do build DEB do tarball de fontes.
- **Compatibilidade DEB:** impede por padrão compilar no host com glibc acima da base do Debian 13, evitando publicar um pacote com requisito de runtime oculto.
- Alinha metadados, documentação e versão para 27.1.8.

## 27.1.7 — empacotamento Debian e AppImage

- **Pacote DEB:** adiciona `packaging/build-deb.sh`, que compila o binário Rust e gera um pacote nativo com dependências GTK/libadwaita, ícone, entrada de aplicativo, metadados AppStream e licença.
- **AppImage:** corrige a instalação do ícone no tema hicolor, distinguindo corretamente SVG e PNG; o modo fino agora falha com diagnóstico explícito se não houver `ldd` para verificar dependências.
- **Debian:** documenta Debian 13 e versões posteriores como alvo de distribuição, além de Ubuntu e derivadas compatíveis.
- Versão 27.1.7.

## 27.1.6 — classificação tipada dos bloqueios e política de remoção

- **Bloqueios tipados (`logic.rs`, `system.rs`, `main.rs`):** a interface reconhece a recusa da verificação normal por um tipo de resultado, não pela busca de `refus`/`recus` no texto. A opção de remoção forçada também aparece quando a checagem autoritativa bloqueia a operação entre a atualização da tela e a execução.
- **Documentação e interface:** README, AppStream, descrição RPM e texto da visão geral distinguem a remoção normal da remoção forçada; deixam explícito que a exceção ignora as verificações do Frank Core e que o gerenciador nativo ainda pode recusar a operação.
- **Teste de regressão:** verifica que uma mensagem genérica contendo “refusing” não é classificada como bloqueio de segurança.
- Versão 27.1.6.

## 27.1.5 — exceção explícita na remoção de kernels

- A remoção normal continua falhando de forma conservadora quando não é possível confirmar a segurança.
- A interface agora explica o motivo do bloqueio e oferece **Remover mesmo assim** somente após uma confirmação destrutiva explícita.
- A exceção também aparece quando a verificação autoritativa falha entre a tela e o comando.
- Versão 27.1.5.

## 27.1.4 — verificações de segurança na remoção de kernels

- **Kernel padrão (Fedora/Debian):** falhas na consulta do bootloader e respostas sem uma entrada reconhecível agora são tratadas como estado desconhecido. A remoção é bloqueada em vez de assumir que nenhum kernel está protegido.
- **GRUB no Debian/Ubuntu:** removido `|| true`; a consulta verifica a existência do `grub-editenv` e procura arquivos `grubenv` legíveis, preservando o código de erro real.
- **Metapacotes Debian/Ubuntu:** a consulta usada na remoção agora distingue uma lista vazia de uma falha do `dpkg-query`. Se não for possível verificar os metapacotes, a remoção é bloqueada.
- **Interface:** a consulta informativa continua tolerante a falhas para não interromper a abertura da tela; a validação autoritativa da remoção falha fechada.
- Versão 27.1.4.


## 27.1.3 — correções de suporte, parsers, rollback e dependências do Mint

- **Linux Mint / LMDE e derivadas (`distro.rs`):** `codename` agora prioriza `UBUNTU_CODENAME` e `DEBIAN_CODENAME` antes de `VERSION_CODENAME`, evitando suites inválidas (ex.: `xia`/`faye`) nos repositórios do XanMod/Liquorix.
- **Restauração do arquivo de chave GPG (`scripts.rs`):** XanMod e Liquorix fazem backup e restauram/removem o arquivo `.gpg` em `/etc/apt/keyrings/` caso `apt update`, a checagem do pacote ou a instalação falhem; isso não reverte efeitos parciais do APT/dpkg.
- **Atualizações no Debian/Ubuntu/Mint e Arch (`scripts.rs`):** o filtro do `apt` inclui o metapacote `linux-xanmod*`; no Arch, os códigos de saída do `checkupdates` (`0`, `2`, erro) são tratados sem mascarar falhas de rede como "sem atualizações".
- **Fedora (`logic.rs`):** `FEDORA_KERNEL_NAMES` usa `kernel-cachyos*` para descobrir variantes como LTO/BORE.
- **Parsers e i18n (`distro.rs`, `sources.rs`, `i18n.rs`, `logic.rs`):** `os-release` preserva `#` e escapes dentro de aspas; `parse_repo_file` compara COPR por domínio e aceita `false`/`no`; `host_of` trata `?query`, `#fragment` e IPv6; `parse_apt_list` ignora comentários inline; `parse_apt_sources` aceita CRLF, linhas em branco com espaços e continuação indentada; `fill` preserva `%d` sem argumento; `redact` trata barra final em `HOME`.
- **Limpeza (`scripts.rs`, `main.rs`):** extraídos `validate_codename` e `render_script`; removido wrapper `launch` desnecessário em `install_page` e limpeza explícita de `selected` ao refiltrar.
- **Dependências de build para Linux Mint (`run.sh`, `frank-appimage.sh`, `README.md`):** carrega `~/.cargo/bin` no `PATH`, verifica se o `rustc` do `apt` atende ao MSRV declarado (no Mint 22 / Ubuntu 24.04 é 1.75 e orienta usar `rustup`), inclui `pkexec`, `curl` e `gnupg`, e alinha as listas de distros com `distro.rs`.
- **Empacotamento RPM (`packaging/frank-core.spec`):** adicionado `Recommends: polkit`.
- Versão 27.1.3.

## 27.1.2 — kernels já instalados na aba Instalar

- A aba **Instalar um kernel** agora **esconde os pacotes que já estão instalados**, em vez de
  listá-los como se fossem novos. A introdução já prometia isso, mas o filtro não existia.
- O motivo é que as ferramentas não filtram sozinhas: o `dnf repoquery --available` do dnf5
  lista até a versão instalada, o `apt-cache search` também, e o `pacman -Ss` mostra o pacote
  instalado igual aos outros. No Fedora/Debian a comparação é pela versão; no Arch, pelo nome.
- No Arch isso também evitava uma reinstalação de verdade: `pacman -Syu linux-zen` com o pacote
  já instalado baixa e reinstala o mesmo kernel. Agora ele nem aparece na lista.
- Removido um widget de "copiar detalhes" duplicado na aba Instalar.
- Versão 27.1.2.

## 27.1.1 — remoção do PsyCachy e revisão

- **Removida a integração PsyCachy** (build comunitário do kernel CachyOS para Ubuntu).
  Saíram o módulo `psycachy.rs`, o fixture da release, o botão "CachyOS (community build)",
  a consulta de release, a instalação via apt, a detecção `psycachy` e as traduções
  correspondentes. O kernel CachyOS do Fedora (COPR) continua disponível.
- Removido código que ficou sem uso após a remoção (`is_ubuntu_family`, `http_get`).
- `po/pt_BR.json` e `src/i18n_pt.rs` limpos (35 entradas a menos).
- README e tabela de arquivos atualizados.
- Versão 27.1.1.

## 27.1.0 — Frank Core

- **Renomeado para Frank Core.** O app passa a fazer parte do ecossistema FrankOS, com o
  nome previsto no `FrankAPPS` para gerenciamento de kernels, manutenção e diagnóstico.
- Binário `frank-core` e ID de aplicativo `io.github.rigobr.FrankCore`; `.desktop`, ícone,
  metainfo AppStream, janela, aba Sobre, diagnóstico e mensagens traduzidas atualizados.
- Ganchos de teste e variáveis internas renomeados (`FRANK_CORE_OS_RELEASE`,
  `FRANK_CORE_FS_ROOT`, `FRANK_YES`, `FRANK_CACHE`), assim como os diretórios temporários.
- **Empacotamento RPM inicial** em `packaging/`: spec para Fedora (Rust + GTK 4 +
  libadwaita), script `build-rpm.sh`, metainfo AppStream e `LICENSE` GPL-3.0.
- README reescrito para o FrankOS, incluindo a seção de pacote RPM.
- Versão reiniciada em 27.1.0 para começar a linha Frank.

*Histórico herdado do Monolito Core; os nomes antigos são mantidos.*

## 26.6.0 — suporte melhor ao Debian

- **Metapacote protegido.** No Debian/Ubuntu, remover o kernel que o metapacote acompanha
  (`linux-image-amd64`, `linux-image-generic`...) derrubava o metapacote junto, e o sistema deixava
  de receber kernels novos. Agora o botão de remover fica desabilitado nesse kernel, com o motivo
  escrito, e o comando de remoção confere de novo na hora. Kernels antigos continuam removíveis.
- **Kernel mais novo do próprio Debian (backports).** Novo botão, o primeiro da lista, só no Debian
  estável (bookworm e trixie). Usa o repositório OFICIAL `<codinome>-backports` (deb.debian.org),
  assinado com a chave que o Debian já tem (nenhuma chave de terceiros), habilita só se ainda não
  estiver, simula antes de instalar e desfaz o que criou se algo falhar. O kernel é assinado para
  Secure Boot, então não há aviso de "não assinado".
- Kernels do Debian aparecem como "Debian" (e os rt como "Realtime") na lista de instalados.
- Aba Fontes: linha "Debian backports" (ativo, desativado ou não detectado), só no Debian estável.
- A busca no Debian continua separada do Ubuntu: o PsyCachy (CachyOS) aparece só no Ubuntu e
  derivadas; o backports só no Debian.

## 26.5.1

Rodada rápida de correções.

- Correção: no script de instalação do CachyOS (PsyCachy), se a pasta temporária não pudesse ser
  criada, a mensagem de erro saía **vazia** (era usada antes de ser definida). Agora aparece o
  texto, com teste que força essa falha.
- Teste novo com 1500 respostas do GitHub corrompidas (cortadas, trocadas, com pedaços removidos):
  nenhuma causa pânico.
- Conferido: toda mensagem com `%s`/`%d` recebe a quantidade certa de argumentos, e nenhuma
  tradução em português tem marcadores diferentes do original.

## 26.5.0

- **CachyOS no Ubuntu (e derivadas):** novo botão "Instalar o kernel CachyOS (build da comunidade)".
  Não existe repositório oficial do CachyOS para Ubuntu/Debian; o que existe é o **PsyCachy**, de um
  mantenedor da comunidade (psygreg), distribuído como `.deb` nas Releases do GitHub. O app:
  consulta a última release antes de perguntar e mostra versão, data, **idade** (avisa se passar de
  90 dias), tamanhos e que NÃO é feito nem assinado pelo CachyOS; confere o SHA-256 de cada arquivo
  contra o valor que o GitHub publica; checa espaço livre em `/` e `/boot` antes de baixar; instala
  imagem e headers com o apt (o `linux-libc-dev` não, para não substituir um pacote do sistema).
  Só aparece em Ubuntu/Mint/Pop!_OS, não no Debian puro (as releases são de Ubuntu).
- A resposta do GitHub é validada com rigor (pré-lançamento, endereço fora do repositório, hash
  ausente, versões diferentes entre imagem e headers, tag estranha são recusados).
- Kernels XanMod, Liquorix e PsyCachy agora aparecem com o tipo certo na lista de instalados
  (antes todos eram "Kernel").
- Correção: a consulta de rede usa só a saída normal do comando; um aviso na saída de erro
  corrompia o JSON.
- `monolito-appimage.sh`: modo **fino** (`--thin`, usa o GTK do sistema, ~2 MB, 13 s) e fallback
  automático quando o empacotamento completo falha; o log completo é gravado e o fim dele aparece
  no erro.

## 26.4.0 — Monolito Core

- **Renomeado para Monolito Core** (antes Nexus Core), módulo do ecossistema Monolito. O Nexus
  26.8.0 (Python) fica congelado como base.
- Binário `monolito-core`; ID do app `io.github.rigobr.MonolitoCore` (mesmo padrão dos outros
  módulos); desktop e ícone com o nome do ID, em `data/`.
- `monolito-core --version` imprime a versão (o launcher Monolito usa isso para mostrar o que está instalado).
- Textos que citavam o Nexus (aviso de falta do `pkexec`, descrição da aba Sobre) reescritos;
  o aviso não promete mais "app store" e "ajustes", que o Core não tem.
- Ganchos de teste renomeados: `MONOLITO_CORE_OS_RELEASE` e `MONOLITO_CORE_FS_ROOT`.

## 26.3.7

- Versões alinhadas com o Ajustes e o Extensões: `gtk4 0.10` e `libadwaita 0.8` (os módulos
  passam a compartilhar a compilação do GTK, que é a parte lenta). Mudança no código: só o
  argumento de `choose` nos diálogos.
- `run.sh` usa uma pasta de compilação fixa e compartilhada (`~/.cache/monolito/target`).
- `./run.sh --appimage`: gera o AppImage com um comando (baixa as ferramentas sozinho, sem FUSE,
  e mantém o visual moderno e o tema escuro). Substitui o `make-appimage.sh`.

## 26.3.6

- **Log persistente removido de verdade**, da arquitetura: saíram a estrutura de registro, a
  gravação e a rotação de arquivos, o método auxiliar de registro, todas as chamadas que gravavam
  eventos, o uso de pastas de estado do usuário e o campo de registro da sessão root e do sistema.
  O app não cria mais nenhum arquivo.
- **Copiar detalhes do erro**: botão opcional (componente reutilizável) que aparece só quando há
  uma falha, em consulta, instalação, remoção, atualização e definição do kernel padrão. Copia
  para a área de transferência versão, distro/backend, operação, código, mensagem e saída, sem
  senhas, tokens, credenciais em URL nem a pasta pessoal. Mostra "Detalhes copiados" por 3 s.
  Nada é gravado em disco.
- **Aba Fontes recuperada** (Sources), ao lado de Sobre: repositórios configurados e fontes
  alternativas por distro (COPR CachyOS e COPR Vanilla no Fedora; XanMod e Liquorix no
  Debian/Ubuntu; repositório oficial e AUR no Arch) com os estados Ativo, Desativado, Não
  detectado e Não verificado. Só lê arquivos de configuração (sem root, sem rede, em segundo
  plano); botão "Verificar fontes" para reler. Em distros imutáveis ou desconhecidas, a aba
  explica por que não há o que listar.
- Corrigido um vazamento na redação do diagnóstico: em `Authorization: Bearer <token>` o token
  passava. Achado pelo teste novo.

## 26.3.5

Aba "Instalar um kernel" com muitas opções:

- A lista ocupa todo o espaço livre da janela (com 24 pacotes só 4 linhas apareciam).
- A saída do comando só aparece quando há o que mostrar (antes era uma caixa vazia enorme).
- Cada pacote vira uma linha legível: versão em destaque, nome e arquitetura embaixo, e o tipo
  (Vanilla, CachyOS, LongTerm, Zen...) como selo; os kernels próprios da distro ficam discretos.
- Ordem do mais novo para o mais velho, comparando versão como número (7.3.10 antes de 7.3.9).
  Antes era alfabética: 7.2.11 aparecia antes de 7.3.3.
- O filtro também acha pelo tipo (digite "vanilla" ou "cachyos").

## 26.3.4

- Aba Sobre refeita: ícone, descrição, e linhas de versão, sistema e licença (valores
  selecionáveis para copiar), com "Feito por Rigo".
- Removido o botão "Abrir pasta de registros".

## 26.3.3

- `run.sh`: um comando só para testar. Confere Rust, GTK 4 e libadwaita (1.5+), oferece instalar o
  que faltar na sua distro, compila e abre. Também tem `--test` e `--no-run`. Substitui o
  `build-and-run.sh`.

## 26.3.2

Rodada de consistência visual (conferida em tema claro, escuro e janela de 640 px).

- A Visão geral agora tem título e subtítulo como as outras abas.
- Selos de estado com significado de cor: verde = em uso, azul = padrão do bootloader, discreto = só instalado.
- Áreas de saída (Atualizações e Instalar) com contorno, margem interna e a mesma altura.
- Cabeçalho no padrão do GNOME (título em negrito) e botão de atualizar com dica.
- Mensagens de status com o mesmo estilo em todas as abas (a de Kernels instalados estava esmaecida).
- "Ler" como botão padrão de linha; "Tentar novamente" como ação principal; carregamento com indicador.
- Português: os atalhos de instalação seguem o mesmo padrão ("Instalar o kernel X").

## 26.3.1

Rodada rápida de busca de bugs.

- Idioma: `LC_ALL=C` (ou `POSIX`) agora força inglês mesmo com `LANG=pt_BR`, e a ordem das
  variáveis é a do gettext/Nexus (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`).
- Arch: o selo "Padrão" não aparecia na lista de kernels, embora o app leia o padrão do
  bootloader (a checagem dependia de uma capacidade que o Arch não tem).
- Novo teste com 3000 entradas aleatórias em 28 funções que leem texto: nenhum pânico.

## 26.3.0 (antes 1.2.0, foco em Fedora)

- Novo atalho no Fedora: **kernel upstream do Fedora Project** (COPR oficial
  `@kernel-vanilla/stable`), com o comando da página oficial e o aviso de Secure Boot.
- Correção: kernels do COPR `@kernel-vanilla` agora aparecem como "Vanilla". Eles se chamam
  `kernel-core`, então o rótulo (que olhava só o nome do pacote, como no Nexus) nunca aparecia.
  Passa a olhar também a versão, e o mesmo vale para o CachyOS.

## 26.2.0 (antes 1.1.0)

- Liquorix no Debian/Ubuntu, ao lado do XanMod (catálogo com um botão por kernel).
  A chave foi conferida numa instalação real do Debian 13: o arquivo traz duas
  chaves principais e só a RSA 4096 (`C5ADB4F3…F8024D`) é confiada e exportada.
- Aviso de Secure Boot nas confirmações dos kernels modificados, com o estado
  lido do firmware (ligado / desligado / desconhecido).
- Debian recém-instalado sem `curl` nem `wget`: o script instala o `curl` antes
  de baixar a chave (XanMod e Liquorix).

## 26.1.0 (antes 1.0.0) — Nexus Core

Renomeado de "Kernel Manager" (0.2) e levado ao mesmo nível do gerenciador de
kernels do Nexus.

- Suporte a Debian/Ubuntu (dpkg/apt, GRUB via `grub-editenv`/`grub-set-default`,
  kernels mainline `linux-image-unsigned-*`, `purge` só dos pacotes da versão) e
  Arch (pacman, kernels de repositório e AUR, leitura do padrão em GRUB,
  systemd-boot, rEFInd e Limine).
- Atalho de XanMod no Debian/Ubuntu: chave com impressão digital conferida,
  repositório pelo codinome da distro e rollback em qualquer falha.
- Sistemas imutáveis e distros sem suporte: a janela explica em vez de falhar.
- `apt-get` com espera pelo lock do dpkg.
- Falha dentro de uma thread de segundo plano chega à tela (antes o app ficava
  preso em "Removendo…").
- Tradução pt-BR/en com o mesmo catálogo do Nexus.
- Nome do binário e ID do app: `nexus-core`.

## 0.2.0 (Kernel Manager, versão antiga)

Proteções de remoção, conferência pós-remoção, ordem natural de versões, senha
só sob demanda, sessão root com timeout dentro da sessão, confirmações, e
correção do filtro da aba Instalar.
