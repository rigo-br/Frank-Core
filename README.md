# Frank Core

O módulo de **gerenciamento de kernels** do ecossistema **FrankOS**, em Rust
(GTK 4 + libadwaita). É a adaptação do Monolito Core (herdado do Nexus 26.8.0)
para a identidade Frank, com as mesmas regras de segurança e as mesmas
mensagens.

O Frank Core é o app previsto no `FrankAPPS` para:

- gerenciamento de kernels;
- manutenção e diagnóstico do sistema;
- suporte a diferentes distribuições Linux, quando tecnicamente viável.

O escopo de compatibilidade é **Fedora tradicional (incluindo spins), Debian,
Ubuntu e Linux Mint**, nos ambientes **GNOME, KDE Plasma e Cinnamon**. As
edições imutáveis/Atomic do Fedora não estão incluídas. O gerenciador de pacotes é detectado
pela distribuição; o ambiente gráfico é detectado separadamente. A interface
GTK 4 + libadwaita é a mesma nos três desktops. Sistemas fora dessa lista não
são considerados suportados.

## O que ele faz

- **Visão geral**: kernel em execução, kernel padrão do bootloader, e se há um kernel de reserva (só afirma "reserva disponível" quando há mesmo 2 ou mais).

- **Kernels instalados**: lista (do mais novo ao mais velho), define o padrão (Fedora e Debian/Ubuntu) e remove um kernel, com as proteções abaixo.

- **Atualizações**: procura e baixa atualizações de kernel usando DNF no Fedora e APT no Debian, Ubuntu e Linux Mint.

- **Instalar um kernel**: busca pacotes nos repositórios habilitados (com filtro), **escondendo os que já estão instalados**, e oferece fontes alternativas compatíveis: XanMod e Liquorix (Debian/Ubuntu/Mint), backports (Debian) e kernels CachyOS/Vanilla (Fedora). Cada ação pede confirmação e informa o estado do Secure Boot.

- **Fontes**: repositórios configurados e fontes alternativas compatíveis com Fedora, Debian, Ubuntu e Mint, com o estado de cada uma: Ativo, Desativado, Não detectado ou Não verificado. É só informativa: lê arquivos de configuração, sem root e sem rede.

- **Sobre**: versão, distribuição, ambiente gráfico detectado e licença. Feito por Rigo.

Português e inglês, pelo idioma do sistema (`LANG`), com o catálogo de
traduções herdado da base. A matriz funcional pretendida cobre Fedora, Debian e Ubuntu nos três desktops;
Linux Mint tem Cinnamon como combinação de referência.
A detecção de desktop possui testes automatizados, mas a integração visual deve
ser validada em sessões reais GNOME, KDE Plasma e Cinnamon antes de declarar
certificação de cada combinação.

## Política de remoção de kernels

A remoção normal aplica verificações antes de executar o gerenciador de pacotes:

1. não remove o kernel em execução;
2. exige identificar o kernel em execução;
3. evita remover o kernel selecionado pelo bootloader;
4. exige que permaneça pelo menos um kernel de reserva (dois instalados antes da remoção);
5. no Debian/Ubuntu, verifica os metapacotes que acompanham o kernel.

A interface mostra o motivo quando uma dessas verificações bloqueia a remoção. Nesse caso, a operação é interrompida e não existe um botão para ignorar a proteção. Atualize a lista e corrija a causa indicada (por exemplo, instale outro kernel, inicialize por um kernel diferente ou repare a leitura do bootloader) antes de tentar novamente.

O aplicativo serializa remoções concorrentes dentro do próprio processo e reexecuta a verificação imediatamente antes de chamar o gerenciador de pacotes e os pacotes Fedora são direcionados por NEVRA completo, incluindo epoch, versão, release e arquitetura (compatível com DNF4 e DNF5). Isso reduz divergências de identidade, mas não torna a operação atômica com alterações externas no bootloader ou no inventário. Depois da remoção, o Frank Core confere os pacotes RPM visados e alerta sobre pacotes inesperadamente removidos; não afirma que consegue reverter efeitos colaterais do gerenciador.
O ambiente gráfico identificado aparece na aba Sobre. A detecção reconhece GNOME, KDE Plasma e Cinnamon por variáveis de sessão XDG e variáveis específicas do desktop; se não identificar, informa "Não identificado" sem impedir a execução.

## Privilégios

Toda ação que muda o sistema roda numa única sessão `pkexec bash` (uma senha por execução). Cada comando é executado com `timeout` por dentro da sessão (150 s nas consultas, 1 h nas operações de pacote), o marcador de fim de comando é aleatório e a senha tem prazo de 5 min. A saída capturada é limitada a 2 MiB por stream. Se uma transação de pacotes exceder o prazo ou a sessão privilegiada terminar sem devolver um status, a sessão é encerrada e novas ações privilegiadas ficam bloqueadas até fechar e reabrir o app; verifique/repare o gerenciador de pacotes antes de tentar novamente. A leitura do kernel padrão no Fedora/Debian pede senha, por isso só acontece quando você clica em "Ler". Sem `pkexec`, as ações de root ficam desligadas, com explicação, e listar continua funcionando.

Nos repositórios de terceiros (XanMod, Liquorix) o script confere a impressão digital da chave **principal** antes de confiar nela; no Liquorix, que publica duas chaves principais (uma DSA de 1024 bits de 2009 e uma RSA de 4096), só a RSA vai para o chaveiro do apt. Se algo falhar, os arquivos de configuração do repositório/chave criados pela operação são restaurados quando possível; efeitos parciais do APT/dpkg podem permanecer e devem ser verificados antes de tentar novamente. Numa instalação nova do Debian, que não traz `curl` nem `wget`, o script instala o `curl` antes de baixar a chave.

O `apt-get` que escreve recebe `-o DPkg::Lock::Timeout=45`, para esperar o atualizador do sistema em vez de falhar na primeira tentativa.

## Compilando

Se preferir instalar à mão, as dependências de desenvolvimento são:

- Fedora: `sudo dnf5 install gtk4-devel libadwaita-devel gcc pkgconf-pkg-config rust cargo` (ou `dnf` se DNF5 não estiver disponível)

- Debian 13 ou mais recente / Ubuntu 24.04+ / Linux Mint 22+: `sudo apt install libgtk-4-dev libadwaita-1-dev build-essential pkg-config curl gnupg pkexec` (Rust 1.83+; se os pacotes da distro forem antigos, instale via `rustup`). Para o AppImage completo, o script também instala as dependências de empacotamento e o helper GDK Pixbuf multiarch.

(Precisa de libadwaita 1.5 ou mais nova.) Depois:

```
bash ./run.sh                # confere as dependências (oferece instalar), compila e abre
bash ./run.sh --test         # roda os testes (inclusive os que executam os scripts de root)
bash ./run.sh --no-run       # só compila
bash ./run.sh --appimage     # gera o AppImage (baixa as ferramentas sozinho; sai em dist/)
```

Os scripts `.sh` do repositório não têm permissão de execução direta de propósito: assim, o GNOME Files não inicia um segundo terminal ao executá-los por duplo clique. Abra um terminal e invoque-os com `bash`. O `run.sh` usa esse mesmo terminal; em caso de erro, mostra o código de saída e mantém a sessão aberta até Enter. A saída completa fica registrada em `~/.local/state/frank-core/`. Para execução automatizada, use `FRANK_NO_PAUSE=1 bash ./run.sh --no-run`.

**Para gerar o AppImage sem abrir outra janela:** no terminal que já está aberto, entre na pasta do projeto e execute `bash ./run.sh --appimage`. Não abra os scripts pelo GNOME Files. Para usar o helper manualmente, execute `bash ./frank-appimage.sh --thin` ou `bash ./frank-appimage.sh --bundle`.

O `run.sh` reconhece exclusivamente Fedora, Debian, Ubuntu e Linux Mint e mostra o comando de instalação correspondente; só o executa se você confirmar (`--yes` confirma sozinho). Debian 13 ou posterior é a base mínima; Ubuntu e Mint precisam oferecer GTK 4 e libadwaita 1.5 ou mais recente.

## Pacote RPM

O empacotamento inicial está em `packaging/`:

```
bash ./packaging/build-rpm.sh          # gera o RPM em packaging/dist/
bash ./packaging/build-rpm.sh --srpm   # gera só o SRPM
```

O resultado é `frank-core-27.3.8-1.<dist>.x86_64.rpm`, instalável com
`sudo dnf5 install ./packaging/dist/frank-core-27.3.8-1.*.x86_64.rpm` (ou `dnf`
quando DNF5 não estiver disponível). O builder tenta recuperar dependências de
compilação ausentes no Fedora antes de iniciar o `rpmbuild`. Veja
`packaging/README.md` para os detalhes e para o caminho de build no Koji.

## Pacote DEB

Para gerar um pacote instalável no Debian 13 ou mais recente:

```bash
bash ./packaging/build-deb.sh
```

O resultado fica em `packaging/dist/` e pode ser instalado com `sudo apt install ./packaging/dist/frank-core_*.deb`. Para detalhes e dependências de build, consulte `packaging/README.md`.

## CI e testes

O workflow `.github/workflows/ci.yml` executa formatação, `cargo check` e testes
em Debian Trixie/testing, Ubuntu 24.04/26.04 e Fedora 45/latest. No Fedora 45,
o job deixa `rpm-build` ausente de propósito para testar a recuperação do builder;
em Debian 13 também gera e inspeciona um pacote DEB. O CI ainda valida os
metadados do aplicativo e a sintaxe dos scripts de empacotamento.

## Código

| Arquivo | O que tem |
| --- | --- |
| `src/logic.rs` | Regras puras de remoção e validações compartilhadas |
| `src/logic/version.rs` | Comparação e ordenação natural de versões de kernel |
| `src/logic/capabilities.rs` | Capacidades e ações disponíveis por distribuição |
| `src/logic/packages.rs` | Parsers, inventários e classificação de pacotes de kernel |
| `src/logic/tests.rs` | Testes unitários das regras de lógica |
| `src/logic/fake_fs.rs` | Sistema de arquivos falso usado pelos testes de fontes |
| `src/desktop.rs` | Detecção independente de GNOME, KDE Plasma e Cinnamon |
| `src/scripts.rs` | Scripts bash privilegiados (GRUB, atualizações e fontes alternativas) |
| `src/system.rs` | Sessão root, consultas e ações por distro |
| `src/distro.rs` | Detecção de distro pelo `os-release` |
| `src/i18n.rs` | Tradução; `po/pt_BR.json` + `tools/gen_i18n.py` geram `src/i18n_pt.rs` |
| `src/sources.rs` | Inventário de fontes de kernel por distro |
| `src/ui/diagnostics.rs` | Diagnósticos, mensagens de falha e cópia de detalhes da interface |
| `src/ui/sources.rs` | Página de fontes da interface |
| `src/main.rs` | Inicialização da aplicação, estado compartilhado e demais páginas |

Para traduzir um texto novo: use `tr("English text")` no código, adicione a tradução em `po/pt_BR.json` e rode `python3 tools/gen_i18n.py` (ele falha se faltar alguma).

## Erros e privacidade

O app **não grava nenhum arquivo de registro**. Quando uma operação falha, a mensagem e a saída do comando aparecem na tela, e um botão opcional **Copiar detalhes do erro** copia para a área de transferência o diagnóstico (versão, distro e backend, operação, código de saída, mensagem e saída do comando) para você colar num relatório. Senhas, tokens, credenciais em URLs e a sua pasta pessoal são retirados do texto. Nada é salvo em disco e nada é enviado sozinho.

## Versões

Padrão do FrankOS: **AA.VV.CC** (ano . versão . correção). O campo de correção vai de `.0` a `.9`; depois de `.9`, incrementa-se o campo de versão e a correção volta a `.0` (por exemplo, `27.2.9` → `27.3.0`). No `Cargo.toml` e nos nomes de arquivo, os campos são escritos sem zeros à esquerda. A versão aparece na aba Sobre e em `frank-core --version`.

## Licença

GPL-3.0-or-later.
