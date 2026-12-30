//! Camada de sistema: sessão privilegiada (`pkexec`), consultas e ações que
//! mudam o sistema, para Fedora e Debian/Ubuntu. Nada aqui toca em GTK.
//!
//! Funções bloqueantes: chame sempre de uma thread de segundo plano.

use crate::distro::{binary_in_path, Backend, Distro};
use crate::i18n::{tr, trf};
use crate::logic::{
    self, Capabilities, CommandResult, DefaultRead, ExtraId, Fs, KernelEntry, RemovalVerdict,
};
use crate::scripts;
use std::fs;
use std::io::{BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Prazo de um comando comum na sessão root (aplicado DENTRO da sessão, por
/// `timeout`, que roda como root e por isso consegue matar o comando travado).
pub const COMMAND_TIMEOUT: u64 = 150;
/// Operações do gerenciador de pacotes: baixam centenas de MB, geram initramfs
/// e atualizam o GRUB. 150 s não bastam, e matar o dnf/dpkg no meio deixa pacote
/// pela metade.
pub const PACKAGE_TIMEOUT: u64 = 3600;
/// Tempo de graça entre o SIGTERM e o SIGKILL do `timeout`, para o dpkg encerrar.
pub const PACKAGE_KILL_GRACE: u64 = 120;
/// Quanto esperar o usuário digitar a senha no polkit.
const AUTH_TIMEOUT: Duration = Duration::from_secs(300);
/// Limite de captura por operação. Os pipes continuam sendo drenados após o
/// limite para impedir deadlock, mas a UI/diagnóstico não acumula logs ilimitados.
const MAX_CAPTURED_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_CAPTURED_LINE_BYTES: usize = 64 * 1024;
/// Prazo das consultas de leitura (rpm, dnf repoquery, dpkg-query, uname): sem
/// rede o gerenciador pode esperar para sempre e o botão ficaria travado.
pub const QUERY_TIMEOUT: Duration = Duration::from_secs(45);

// ------------------------------------------------------------------ utilidades

/// Marcador de fim de comando: 128 bits aleatórios, único por comando. Com um
/// marcador previsível, um comando que imprimisse a linha do marcador faria o
/// app devolver sucesso falso numa ação root.
fn new_marker(prefix: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut bytes = [0u8; 16];
    let random_ok = fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .is_ok();
    if !random_ok {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let count = COUNTER.fetch_add(1, Ordering::SeqCst) as u128;
        bytes = (nanos ^ (count << 64) ^ u128::from(std::process::id())).to_le_bytes();
    }
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("__FRANK_{prefix}_{hex}__")
}

/// `Path::is_dir()` que devolve false em vez de falhar quando o caminho não pode
/// ser inspecionado (`/boot/efi` é `drwx------ root` numa UEFI padrão).
fn path_is_dir(path: &str) -> bool {
    fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false)
}

fn kill_group(pid: u32) {
    // O grupo foi criado com `process_group(0)`, então pgid == pid. Se o alvo for
    // root, o kill de usuário comum falha — é por isso que o prazo real é
    // aplicado dentro da sessão pelo `timeout`; isto é só o melhor esforço.
    let _ = Command::new("kill")
        .arg("-KILL")
        .arg("--")
        .arg(format!("-{pid}"))
        .status();
}

/// Se há `pkexec` no PATH.
pub fn pkexec_available() -> bool {
    binary_in_path("pkexec")
}

/// Fedora 45 usa DNF5. Prefere o comando compatível `dnf`, mas aceita o nome
/// explícito `dnf5` quando a instalação não fornece o alias.
fn fedora_dnf_binary() -> &'static str {
    fedora_dnf_binary_from(binary_in_path("dnf"), binary_in_path("dnf5"))
}

fn fedora_dnf_binary_from(has_dnf: bool, has_dnf5: bool) -> &'static str {
    if has_dnf {
        "dnf"
    } else if has_dnf5 {
        "dnf5"
    } else {
        "dnf"
    }
}

/// Leitura de arquivos do sistema real para a aba Fontes.
/// `FRANK_CORE_FS_ROOT` (gancho de teste) aponta uma árvore falsa no lugar de `/`.
pub struct RealFs {
    root: Option<PathBuf>,
}

impl RealFs {
    pub fn new() -> Self {
        Self {
            root: std::env::var_os("FRANK_CORE_FS_ROOT").map(PathBuf::from),
        }
    }

    fn path(&self, path: &str) -> PathBuf {
        match &self.root {
            Some(root) => root.join(path.trim_start_matches('/')),
            None => PathBuf::from(path),
        }
    }
}

impl Fs for RealFs {
    fn read(&self, path: &str) -> Option<String> {
        fs::read(self.path(path))
            .ok()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }
    fn is_file(&self, path: &str) -> bool {
        fs::metadata(self.path(path))
            .map(|m| m.is_file())
            .unwrap_or(false)
    }
    fn is_dir(&self, path: &str) -> bool {
        fs::metadata(self.path(path))
            .map(|m| m.is_dir())
            .unwrap_or(false)
    }
    fn list(&self, dir: &str) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.path(dir))
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .filter_map(|e| e.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}

/// Fontes de kernel deste sistema. Só lê arquivos de configuração: roda sem root, sem rede e
/// sem chamar o gerenciador de pacotes.
pub fn scan_sources(backend: Backend, debian_proper: bool) -> crate::sources::Report {
    crate::sources::scan_for(backend, &RealFs::new(), debian_proper)
}

// ------------------------------------------------------------------ sessão root

/// Mantém UM processo `bash` elevado (via pkexec) vivo durante a execução. A
/// primeira ação privilegiada pede a senha (popup do polkit); as seguintes
/// reaproveitam a mesma sessão.
///
/// Cada comando roda como `timeout -k G T bash -c '...' </dev/null`:
///  * o `timeout` (que é root) derruba o comando se travar — o usuário comum não
///    consegue mandar sinal para um processo do pkexec;
///  * `</dev/null` impede o comando de comer as linhas seguintes do stdin da
///    sessão, onde vem o marcador de fim de comando.
///
/// `run` é bloqueante e deve ser chamado de uma thread de segundo plano.
#[derive(Clone)]
pub struct RootSession {
    inner: Arc<Mutex<Option<SessionInner>>>,
    /// Pid da sessão atual (0 = nenhuma), fora do Mutex para o `shutdown`
    /// conseguir matar a sessão mesmo com um comando em andamento.
    pid: Arc<AtomicU32>,
    /// Se uma transação de pacotes foi morta por timeout, bloqueia novas ações
    /// nesta sessão até o app ser reiniciado e o gerenciador ser verificado.
    package_manager_interrupted: Arc<std::sync::atomic::AtomicBool>,
    /// Comando que abre a sessão elevada (`pkexec bash ...`); os testes trocam por um `bash` comum.
    argv: Vec<String>,
}

struct SessionInner {
    child: Child,
    stdin: ChildStdin,
    /// Linhas lidas do stdout do root; `None` = fim do fluxo.
    lines: Receiver<Option<String>>,
}

impl RootSession {
    pub fn new() -> Self {
        let argv = ["pkexec", "bash", "--noprofile", "--norc"]
            .map(String::from)
            .to_vec();
        Self::with_argv(argv)
    }

    fn with_argv(argv: Vec<String>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(None)),
            pid: Arc::new(AtomicU32::new(0)),
            package_manager_interrupted: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            argv,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<SessionInner>> {
        match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    fn spawn(&self) -> Result<SessionInner, CommandResult> {
        let mut child = Command::new(&self.argv[0])
            .args(&self.argv[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            // Grupo de processos próprio (pgid = pid): dá para derrubar a sessão
            // inteira, não só o bash.
            .process_group(0)
            .spawn()
            .map_err(|e| {
                CommandResult::new(
                    126,
                    trf("Could not start the privileged session (pkexec): %s", &[&e]),
                )
            })?;
        let pid = child.id();
        let stdout = child.stdout.take().expect("stdout piped");
        let mut stdin = child.stdin.take().expect("stdin piped");

        // Thread leitora: assim a espera por uma resposta tem prazo de verdade
        // (recv_timeout), inclusive enquanto o polkit espera a senha.
        // Canal limitado: se o processo privilegiado despejar logs muito
        // rapidamente, o leitor bloqueia em vez de enfileirar memória sem limite.
        let (sender, lines) = mpsc::sync_channel::<Option<String>>(64);
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut chunk = [0u8; 8192];
            let mut line = Vec::with_capacity(4096);
            let mut line_truncated = false;
            loop {
                let count = match reader.read(&mut chunk) {
                    Ok(0) | Err(_) => {
                        if !line.is_empty() || line_truncated {
                            if line_truncated {
                                line.extend_from_slice(b" [line truncated]");
                            }
                            let _ = sender.send(Some(String::from_utf8_lossy(&line).into_owned()));
                        }
                        let _ = sender.send(None);
                        break;
                    }
                    Ok(count) => count,
                };
                for byte in &chunk[..count] {
                    if *byte == b'\n' {
                        if line_truncated {
                            line.extend_from_slice(b" [line truncated]");
                        }
                        if sender
                            .send(Some(String::from_utf8_lossy(&line).into_owned()))
                            .is_err()
                        {
                            return;
                        }
                        line.clear();
                        line_truncated = false;
                    } else if line.len() < MAX_CAPTURED_LINE_BYTES {
                        line.push(*byte);
                    } else {
                        line_truncated = true;
                    }
                }
            }
        });

        let ready = new_marker("READY");
        // Junta stderr no stdout dali em diante e sinaliza que autenticou.
        if writeln!(stdin, "exec 2>&1\necho {ready}:0")
            .and_then(|_| stdin.flush())
            .is_err()
        {
            Self::discard(Some(child), pid);
            return Err(CommandResult::new(
                126,
                tr("Authentication cancelled or pkexec unavailable."),
            ));
        }
        let session = SessionInner {
            child,
            stdin,
            lines,
        };
        let (_, status, _) = read_until(&session.lines, &ready, Instant::now() + AUTH_TIMEOUT);
        if status.is_none() {
            Self::discard(Some(session.child), pid);
            return Err(CommandResult::new(
                126,
                tr("Authentication cancelled or expired."),
            ));
        }
        self.pid.store(pid, Ordering::SeqCst);
        Ok(session)
    }

    fn discard(child: Option<Child>, pid: u32) {
        kill_group(pid);
        if let Some(mut child) = child {
            let _ = child.kill();
            thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }

    fn drop_session(&self, guard: &mut Option<SessionInner>) {
        self.pid.store(0, Ordering::SeqCst);
        if let Some(session) = guard.take() {
            let pid = session.child.id();
            drop(session.stdin);
            Self::discard(Some(session.child), pid);
        }
    }

    /// Roda `command` (uma linha de shell) como root. Devolve (status, saída com
    /// stdout e stderr juntos).
    pub fn run(&self, command: &str, timeout: u64, kill_after: u64) -> CommandResult {
        self.run_inner(command, timeout, kill_after, false)
    }

    fn run_inner(
        &self,
        command: &str,
        timeout: u64,
        kill_after: u64,
        package_operation: bool,
    ) -> CommandResult {
        let mut guard = self.lock();
        // Recheck while holding the mutex: another thread may have timed out a
        // package transaction while this caller was waiting for the session.
        if self.package_manager_interrupted.load(Ordering::SeqCst) {
            return CommandResult::new(
                125,
                tr("A previous package-manager operation timed out. Further privileged actions are blocked in this session. Close the app, inspect/recover the package manager, then reopen it."),
            );
        }
        if guard.is_none() {
            match self.spawn() {
                Ok(session) => *guard = Some(session),
                Err(failure) => return failure,
            }
        }
        let timeout = timeout.max(1);
        let kill_after = kill_after.max(1);
        let marker = new_marker("END");
        let command = logic::with_apt_lock_wait(command);
        let line = format!(
            "timeout -k {kill_after} {timeout} bash -c {} </dev/null\nprintf '\\n%s:%s\\n' {marker} \"$?\"\n",
            logic::shell_quote(&command)
        );
        let session = guard.as_mut().expect("sessão recém-criada");
        if session
            .stdin
            .write_all(line.as_bytes())
            .and_then(|_| session.stdin.flush())
            .is_err()
        {
            // Uma escrita pode falhar depois de enviar apenas parte da linha. Para
            // consultas isso encerra a sessão; para transações, não sabemos se o
            // shell chegou a iniciar o gerenciador, então o estado fica bloqueado.
            if package_operation {
                self.package_manager_interrupted
                    .store(true, Ordering::SeqCst);
            }
            self.drop_session(&mut guard);
            let mut message =
                tr("Privileged session ended before the command status could be confirmed.");
            if package_operation {
                message.push('\n');
                message.push_str(&tr("Package-manager state is unknown because the privileged command could not be confirmed. Further privileged actions are blocked; close the app, inspect/recover the package manager, then reopen it."));
            }
            return CommandResult::new(126, message);
        }

        // Margem além do `timeout` interno, que é quem realmente mata o comando.
        let deadline = Instant::now() + Duration::from_secs(timeout + kill_after + 30);
        let (mut lines, status, why) = read_until(&session.lines, &marker, deadline);
        match status {
            None => {
                if package_operation {
                    // Sem marcador não há confirmação de como a transação terminou.
                    // Trate EOF/timeout como estado potencialmente interrompido.
                    self.package_manager_interrupted
                        .store(true, Ordering::SeqCst);
                }
                self.drop_session(&mut guard);
                lines.push(if why == "timeout" {
                    trf(
                        "(timed out after %ss with no response — command cancelled)",
                        &[&timeout],
                    )
                } else {
                    tr("(privileged session ended unexpectedly)")
                });
                if package_operation {
                    lines.push(tr(
                        "Package-manager state is unknown because the privileged session ended before returning a status. Further privileged actions are blocked; close the app, inspect/recover the package manager, then reopen it.",
                    ));
                }
                CommandResult::new(126, lines.join("\n"))
            }
            Some(code) => {
                if code == 124 || code == 137 {
                    if package_operation {
                        self.package_manager_interrupted
                            .store(true, Ordering::SeqCst);
                    }
                    self.drop_session(&mut guard);
                    lines.push(trf(
                        "(timed out after %ss — privileged session closed; if this was a package operation, verify the package manager before retrying)",
                        &[&timeout],
                    ));
                }
                CommandResult::new(code, lines.join("\n"))
            }
        }
    }

    /// Comando comum (consulta, ação curta).
    pub fn run_quick(&self, command: &str) -> CommandResult {
        self.run(command, COMMAND_TIMEOUT, 5)
    }

    /// Operação do gerenciador de pacotes, com prazo longo.
    pub fn run_pkg(&self, command: &str) -> CommandResult {
        self.run_inner(command, PACKAGE_TIMEOUT, PACKAGE_KILL_GRACE, true)
    }

    /// Encerra a sessão. Não pode travar a janela: se um comando root está em
    /// andamento (o lock não vem), a sessão é morta em vez de esperada.
    pub fn shutdown(&self) {
        let start = Instant::now();
        loop {
            match self.inner.try_lock() {
                Ok(mut guard) => {
                    if let Some(session) = guard.as_mut() {
                        let _ = writeln!(session.stdin, "exit");
                    }
                    self.drop_session(&mut guard);
                    return;
                }
                Err(std::sync::TryLockError::Poisoned(poisoned)) => {
                    let mut guard = poisoned.into_inner();
                    self.drop_session(&mut guard);
                    return;
                }
                Err(std::sync::TryLockError::WouldBlock) => {
                    if start.elapsed() > Duration::from_secs(2) {
                        let pid = self.pid.swap(0, Ordering::SeqCst);
                        // Comando root em andamento: a sessão é morta para não ficar rodando sem janela.
                        if pid != 0 {
                            kill_group(pid);
                        }
                        return;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
}

/// Lê linhas até achar `marker:CÓDIGO`. Devolve (linhas, código, motivo). O
/// marcador precisa ter a forma exata e ser o DESTE comando; texto à esquerda
/// dele (saída sem `\n` final) é preservado.
fn read_until(
    lines: &Receiver<Option<String>>,
    marker: &str,
    deadline: Instant,
) -> (Vec<String>, Option<i32>, &'static str) {
    fn finish(
        mut out: Vec<String>,
        status: Option<i32>,
        why: &'static str,
        truncated: bool,
    ) -> (Vec<String>, Option<i32>, &'static str) {
        if truncated {
            out.push("[output truncated after 2 MiB]".to_owned());
        }
        (out, status, why)
    }

    let mut out = Vec::new();
    let mut captured = 0usize;
    let mut truncated = false;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return finish(out, None, "timeout", truncated);
        }
        match lines.recv_timeout(remaining) {
            Ok(Some(text)) => {
                // O marcador precisa ser a linha inteira no formato exato. O
                // comando de origem sempre o imprime numa nova linha.
                if let Some(after) = text.strip_prefix(marker) {
                    if let Some(code) = after
                        .strip_prefix(':')
                        .and_then(|value| value.parse::<i32>().ok())
                    {
                        // O marcador é precedido por newline para ser uma linha exata.
                        // Remove somente a linha vazia que esse delimitador acrescenta.
                        if out.last().is_some_and(String::is_empty) {
                            out.pop();
                        }
                        return finish(out, Some(code), "", truncated);
                    }
                }
                let separator_bytes = if out.is_empty() { 0 } else { 1 };
                let available = MAX_CAPTURED_OUTPUT_BYTES.saturating_sub(captured);
                if text.is_empty() {
                    if available >= separator_bytes {
                        out.push(String::new());
                        captured += separator_bytes;
                    } else {
                        truncated = true;
                    }
                } else if available > separator_bytes {
                    let payload_budget = available - separator_bytes;
                    let mut keep = text.len().min(payload_budget);
                    while !text.is_char_boundary(keep) {
                        keep -= 1;
                    }
                    if keep > 0 {
                        out.push(text[..keep].to_owned());
                        captured += separator_bytes + keep;
                    }
                    if keep < text.len() {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }
            }
            Ok(None) | Err(RecvTimeoutError::Disconnected) => {
                return finish(out, None, "eof", truncated)
            }
            Err(RecvTimeoutError::Timeout) => return finish(out, None, "timeout", truncated),
        }
    }
}

// ------------------------------------------------------------------ comandos comuns

/// Lê completamente um pipe para não bloquear o filho, armazenando no máximo
/// 2 MiB por stream. A parte excedente é descartada, não acumulada em memória.
fn read_capped<R: Read>(mut reader: R) -> Vec<u8> {
    let mut stored = Vec::with_capacity(64 * 1024);
    let mut chunk = [0u8; 8192];
    let mut truncated = false;
    loop {
        let count = match reader.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(count) => count,
        };
        let available = MAX_CAPTURED_OUTPUT_BYTES.saturating_sub(stored.len());
        let keep = count.min(available);
        stored.extend_from_slice(&chunk[..keep]);
        if keep < count {
            truncated = true;
        }
    }
    if truncated {
        stored.extend_from_slice(b"\n[output truncated after 2 MiB]");
    }
    stored
}

/// Roda um comando sem privilégio, com prazo. Junta stdout e stderr.
fn run_split(program: &str, args: &[&str], timeout: Duration) -> (CommandResult, String) {
    let mut child = match Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
    {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (
                CommandResult::new(
                    -1,
                    trf("Failed to start %s: command not found.", &[&program]),
                ),
                String::new(),
            );
        }
        Err(error) => {
            return (
                CommandResult::new(-1, trf("Failed to start %s: %s", &[&program, &error])),
                String::new(),
            )
        }
    };
    let pid = child.id();
    let stdout = child.stdout.take().expect("stdout piped");
    let stderr = child.stderr.take().expect("stderr piped");
    let out_thread = thread::spawn(move || read_capped(stdout));
    let err_thread = thread::spawn(move || read_capped(stderr));

    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(-1),
            Ok(None) => {
                if Instant::now() >= deadline {
                    timed_out = true;
                    kill_group(pid);
                    let _ = child.kill();
                    let _ = child.wait();
                    break -1;
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(_) => break -1,
        }
    };
    let out = out_thread.join().unwrap_or_default();
    let err = err_thread.join().unwrap_or_default();
    let stdout = String::from_utf8_lossy(&out).into_owned();
    let stderr = String::from_utf8_lossy(&err).into_owned();
    // `CommandResult.output` junta as duas saídas (para mostrar ao usuário); a segunda devolvida é só a saída normal.
    let mut combined = stdout.clone();
    if !stderr.trim().is_empty() {
        if !combined.is_empty() {
            combined.push('\n');
        }
        combined.push_str(stderr.trim());
    }
    if timed_out {
        combined.push('\n');
        combined.push_str(&trf(
            "(timed out after %ss — command cancelled)",
            &[&timeout.as_secs()],
        ));
        return (CommandResult::new(124, combined.trim().to_owned()), stdout);
    }
    (CommandResult::new(status, combined), stdout)
}

/// Roda um comando sem privilégio, com prazo. A saída é a normal e a de erro juntas.
pub fn run_command(program: &str, args: &[&str], timeout: Duration) -> CommandResult {
    run_split(program, args, timeout).0
}

/// Falha de uma consulta de leitura (rpm, dpkg-query, dnf repoquery...). `message` é o que a tela
/// mostra (só a primeira linha); `status` e `output` ficam para o diagnóstico que a pessoa pode
/// copiar, para o relatório não perder o código de saída nem a saída completa.
#[derive(Clone, Debug)]
pub struct QueryError {
    pub message: String,
    pub status: i32,
    pub output: String,
}

impl std::fmt::Display for QueryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

fn query_error(what: &str, result: &CommandResult) -> QueryError {
    let first = result
        .output
        .trim()
        .lines()
        .next()
        .map(str::to_owned)
        .unwrap_or_else(|| tr("unknown error"));
    QueryError {
        message: trf("%s failed (%d): %s", &[&what, &result.status, &first]),
        status: result.status,
        output: result.output.clone(),
    }
}

/// Versão do kernel em execução, ou "" se não deu para saber.
///
/// O "" é parte do contrato: devolver a mensagem de erro no lugar da versão faria
/// nenhum kernel casar com ela e a interface habilitaria o botão de remover
/// justamente para o kernel em execução. Tenta duas vezes porque `uname -r` é das
/// coisas mais rápidas do sistema: se falhou uma vez, quase sempre foi um `fork()`
/// sem memória momentânea. Quem falhou DUAS vezes é tratado como desconhecido, e a
/// regra 2 de `check_kernel_removal` trava tudo.
pub fn running_kernel() -> String {
    for attempt in 0..2 {
        let result = run_command("uname", &["-r"], QUERY_TIMEOUT);
        if result.success() && !result.output.trim().is_empty() {
            return result.output.trim().to_owned();
        }
        if attempt == 0 {
            thread::sleep(Duration::from_millis(200));
        }
    }
    String::new()
}

// ------------------------------------------------------------------ o sistema

/// Tudo o que o gerenciador faz, para a distro em que está rodando.
#[derive(Clone)]
pub struct System {
    pub distro: Distro,
    pub backend: Backend,
    pub root: RootSession,
    /// Serializa o ciclo inteiro de preflight + remoção dentro deste processo.
    /// O lock do gerenciador continua sendo a autoridade para transações externas.
    removal_lock: Arc<Mutex<()>>,
}

impl System {
    pub fn new() -> Self {
        let distro = Distro::detect();
        let backend = distro.backend();
        let root = RootSession::new();
        Self {
            distro,
            backend,
            root,
            removal_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn capabilities(&self) -> Capabilities {
        let mut caps = logic::capabilities(self.backend, pkexec_available());
        // O backports só aparece em lançamentos estáveis numerados do Debian; testing/sid e derivadas ficam de fora.
        if !self.distro.is_debian_stable() {
            caps.extra_kernels
                .retain(|e| e.id != ExtraId::DebianBackports);
        }
        caps
    }

    /// Kernels instalados. `Err` quando a consulta falha: "o gerenciador deu erro"
    /// não é "não há kernels", e a tela afirmava "0 kernels" sem aviso.
    pub fn installed_kernels(&self) -> Result<Vec<KernelEntry>, QueryError> {
        const TRUNCATED: &str = "[output truncated after 2 MiB]";
        match self.backend {
            Backend::Fedora => {
                let (result, inventory) = run_split(
                    "rpm",
                    &[
                        "-qa",
                        "kernel*",
                        "--qf",
                        "%{NAME}\\t%{VERSION}-%{RELEASE}.%{ARCH}\\n",
                    ],
                    QUERY_TIMEOUT,
                );
                if !result.success() || inventory.contains(TRUNCATED) {
                    let failure = if result.success() {
                        CommandResult::new(
                            1,
                            format!(
                                "{}\n{}",
                                tr("The installed-kernel query returned truncated output; refusing to treat the inventory as complete."),
                                result.output
                            ),
                        )
                    } else {
                        result
                    };
                    return Err(query_error(&tr("the package manager"), &failure));
                }
                Ok(logic::parse_rpm_kernels(&inventory))
            }
            Backend::Debian => {
                let r = run_command(
                    "dpkg-query",
                    &["-W", "-f=${Package}\t${Status}\n", "linux-image-*"],
                    QUERY_TIMEOUT,
                );
                if !r.success() || r.output.contains(TRUNCATED) {
                    let failure = if r.success() {
                        CommandResult::new(
                            1,
                            format!(
                                "{}\n{}",
                                tr("The installed-kernel query returned truncated output; refusing to treat the inventory as complete."),
                                r.output
                            ),
                        )
                    } else {
                        r
                    };
                    return Err(query_error(&tr("the package manager"), &failure));
                }
                Ok(logic::parse_dpkg_kernels(&r.output))
            }
            _ => Ok(Vec::new()),
        }
    }

    /// Metapacotes que acompanham um kernel (só Debian/Ubuntu). Para a interface,
    /// uma falha de consulta apenas omite a explicação; a remoção usa a variante
    /// checked abaixo e falha fechada.
    pub fn kernel_metapackages(&self) -> Vec<logic::Meta> {
        self.kernel_metapackages_checked().unwrap_or_default()
    }

    /// Consulta autoritativa dos metapacotes. Falha de dpkg-query não pode ser
    /// confundida com ausência de metapacotes durante uma operação destrutiva.
    fn kernel_metapackages_checked(&self) -> Result<Vec<logic::Meta>, String> {
        if self.backend != Backend::Debian {
            return Ok(Vec::new());
        }
        let r = run_command(
            "dpkg-query",
            &[
                "-W",
                "-f=${Package}\t${Status}\t${Depends}\n",
                "linux-image-*",
            ],
            QUERY_TIMEOUT,
        );
        if r.success() {
            Ok(logic::parse_dpkg_metapackages(&r.output))
        } else {
            Err(r.output.trim().to_owned())
        }
    }

    /// Pacotes de kernel disponíveis. Roda sem privilégio: consultar o que existe
    /// não precisa de root nem de senha.
    pub fn available_kernel_packages(&self) -> Result<Vec<String>, QueryError> {
        let (result, packages) = match self.backend {
            Backend::Fedora => {
                let qf = "%{name}-%{version}-%{release}.%{arch}\n";
                let mut args = vec!["repoquery", "-C", "--available", "--qf", qf];
                args.extend(logic::FEDORA_KERNEL_NAMES);
                // Primeiro só o cache local (quase instantâneo); só vai à rede se
                // o cache não tiver nada aproveitável.
                let cached = run_command(fedora_dnf_binary(), &args, QUERY_TIMEOUT);
                let result = if cached.success() && !cached.output.trim().is_empty() {
                    cached
                } else {
                    let mut args = vec!["repoquery", "--available", "--qf", qf];
                    args.extend(logic::FEDORA_KERNEL_NAMES);
                    run_command(fedora_dnf_binary(), &args, QUERY_TIMEOUT)
                };
                let packages = logic::parse_available_fedora(&result.output);
                (result, packages)
            }
            Backend::Debian => {
                let result = run_command(
                    "apt-cache",
                    &["search", "--names-only", "^linux-image-(unsigned-)?[0-9]"],
                    QUERY_TIMEOUT,
                );
                let packages = logic::parse_available_debian(&result.output);
                (result, packages)
            }
            _ => return Ok(Vec::new()),
        };
        if !result.success() {
            return Err(query_error(&tr("the package manager"), &result));
        }
        let mut packages = packages;
        logic::sort_packages(self.backend, &mut packages);
        // O dnf5/apt podem mostrar pacotes que já estão instalados: some com eles para
        // ninguém reinstalar/baixar o mesmo kernel sem querer.
        let installed = self.installed_kernels()?;
        packages = logic::hide_installed(self.backend, packages, &installed);
        Ok(packages)
    }

    // ---------------------------------------------------------- kernel padrão

    /// Lê o kernel padrão do bootloader. Fedora e Debian precisam de root
    /// (`grubby`/`grub-editenv`).
    pub fn read_default_kernel(&self) -> DefaultRead {
        match self.backend {
            Backend::Fedora => {
                let r = self.root.run_quick("grubby --default-kernel");
                if !r.success() {
                    return self.unavailable_or_none(&r);
                }
                let parsed = logic::parse_default_fedora(&r.output);
                if parsed.is_none() {
                    return DefaultRead::Unavailable(tr("The bootloader did not return a recognizable default kernel; refusing to assume that no kernel is protected."));
                }
                DefaultRead::Known(parsed)
            }
            Backend::Debian => {
                // Sem GRUB_DEFAULT=saved o padrão é implicitamente "o mais novo",
                // escolhido pelo GRUB em tempo de boot; só reportamos o que dá para
                // ler do `grubenv` sem alterar nada.
                let r = self.root.run_quick(
                    "if ! command -v grub-editenv >/dev/null 2>&1; then echo 'grub-editenv is not installed' >&2; exit 127; fi; \
                     for f in /boot/grub/grubenv /boot/efi/EFI/*/grubenv; do \
                       [ -r \"$f\" ] || continue; grub-editenv \"$f\" list; exit $?; \
                     done; echo 'No readable GRUB environment file found' >&2; exit 2",
                );
                if !r.success() {
                    return self.unavailable_or_none(&r);
                }
                let parsed = logic::parse_default_debian(&r.output);
                if parsed.is_none() {
                    return DefaultRead::Unavailable(tr("GRUB has no recognizable saved kernel entry; refusing to assume which kernel boots by default."));
                }
                DefaultRead::Known(parsed)
            }
            _ => DefaultRead::Known(None),
        }
    }

    fn unavailable_or_none(&self, r: &CommandResult) -> DefaultRead {
        if logic::AUTH_DEAD_STATUSES.contains(&r.status) {
            return DefaultRead::Unavailable(trf(
                "The privileged session ended before the bootloader's choice could be read (%s), so there is no way to tell which kernel the machine boots.",
                &[&r.output.trim()],
            ));
        }
        DefaultRead::Unavailable(trf(
            "The bootloader query failed (%s); the default kernel cannot be verified safely.",
            &[&r.output.trim()],
        ))
    }

    pub fn set_default_kernel(&self, entry: &KernelEntry) -> CommandResult {
        match self.backend {
            Backend::Fedora => {
                if !logic::fedora_uses_grub(path_is_dir) {
                    return CommandResult::new(
                        1,
                        tr("This system seems to use systemd-boot instead of GRUB2 — grubby does not apply here. Change the default kernel with the systemd-boot tool (`bootctl set-default` or the boot menu) instead of this app."),
                    );
                }
                let target = format!("/boot/vmlinuz-{}", entry.version);
                self.root.run_quick(&format!(
                    "grubby --set-default {}",
                    logic::shell_quote(&target)
                ))
            }
            Backend::Debian => self
                .root
                .run_quick(&scripts::set_default_debian_script(&entry.version)),
            _ => CommandResult::new(
                1,
                tr("Setting the default kernel is not supported on this distribution."),
            ),
        }
    }

    // ---------------------------------------------------------- remoção

    /// Remove um kernel. A política é reavaliada imediatamente antes de chamar o
    /// gerenciador e os pacotes-alvo são endereçados por identidade exata. Não é
    /// uma transação atômica com mudanças externas de bootloader/inventário: o lock
    /// do gerenciador protege a transação de pacotes, não toda a máquina.
    pub fn remove_kernel(&self, entry: &KernelEntry) -> CommandResult {
        // Duas remoções simultâneas poderiam aprovar o mesmo fallback antes de
        // qualquer uma executar. Serializa o preflight e a transação no app.
        let _operation = self
            .removal_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let verdict = self.authoritative_removal_check(entry);
        if !verdict.allowed {
            return CommandResult::new(1, verdict.reason);
        }
        self.remove_kernel_packages(entry)
    }

    fn remove_kernel_packages(&self, entry: &KernelEntry) -> CommandResult {
        let (result, targeted) = match self.backend {
            Backend::Fedora => self.remove_fedora(&entry.package, &entry.version),
            Backend::Debian => self.remove_debian(&entry.version),
            _ => {
                return CommandResult::new(
                    1,
                    tr("Removing kernels is not supported on this distribution."),
                )
            }
        };
        if result.success() {
            return logic::confirm_removal(
                entry,
                &targeted,
                self.installed_kernels().map_err(|e| e.message),
                result,
            );
        }
        result
    }

    fn authoritative_removal_check(&self, entry: &KernelEntry) -> RemovalVerdict {
        let running = running_kernel();
        let installed = match self.installed_kernels() {
            Ok(list) => list,
            Err(error) => {
                return RemovalVerdict {
                    allowed: false,
                    reason: trf(
                        "Could not list the installed kernels (%s); refusing to remove one so the machine is never left without a fallback.",
                        &[&error.message],
                    ),
                };
            }
        };
        if !installed
            .iter()
            .any(|current| current.package == entry.package && current.version == entry.version)
        {
            return RemovalVerdict {
                allowed: false,
                reason: tr("The selected kernel is no longer installed or its package identity changed; refresh the kernel list before removing anything."),
            };
        }
        let default = match self.read_default_kernel() {
            DefaultRead::Known(version) => version,
            // Falha FECHADO: sem saber o que o bootloader aponta, não dá para
            // afirmar que a remoção é segura.
            DefaultRead::Unavailable(why) => {
                return RemovalVerdict {
                    allowed: false,
                    reason: trf(
                        "Could not read the bootloader's kernel choice (%s); refusing to remove, because it may be the one the machine boots next time.",
                        &[&why],
                    ),
                };
            }
        };
        let metas = match self.kernel_metapackages_checked() {
            Ok(metas) => metas,
            Err(error) => {
                return RemovalVerdict {
                    allowed: false,
                    reason: trf(
                        "Could not verify Debian kernel metapackages (%s); refusing to remove a kernel because it may be protected.",
                        &[&error],
                    ),
                };
            }
        };
        logic::check_kernel_removal_full(entry, &running, default.as_deref(), &installed, &metas)
    }

    fn remove_fedora(&self, core_package: &str, version: &str) -> (CommandResult, Vec<String>) {
        let (listed, inventory) = run_split(
            "rpm",
            &[
                "-qa",
                "--qf",
                "%{NAME}\\t%{EPOCHNUM}\\t%{VERSION}\\t%{RELEASE}\\t%{ARCH}\\n",
            ],
            QUERY_TIMEOUT,
        );
        if !listed.success() || !logic::rpm_inventory_is_valid(&inventory) {
            return (
                CommandResult::new(
                    1,
                    format!(
                        "{}\n{}",
                        tr("Could not obtain a complete, structured RPM inventory; refusing to remove a kernel."),
                        listed.output
                    ),
                ),
                vec![],
            );
        }
        let candidates = logic::removal_candidates(&inventory, core_package, version);
        if candidates.is_empty() {
            return (
                CommandResult::new(
                    1,
                    trf("No rpm package matching version %s was found.", &[&version]),
                ),
                vec![],
            );
        }
        let quoted = candidates
            .iter()
            .map(|p| logic::shell_quote(p))
            .collect::<Vec<_>>()
            .join(" ");
        let before = logic::rpm_package_specs(&inventory);
        // DNF4 tinha o alias remove-nevra, removido no DNF5. As specs passadas
        // aqui são NEVRA completas, então `remove` mantém a identidade exata nos dois.
        let mut result = self.root.run_pkg(&format!(
            "{} remove -y --setopt=clean_requirements_on_remove=False {quoted}",
            fedora_dnf_binary()
        ));
        if result.success() {
            let (checked, after_inventory) = run_split(
                "rpm",
                &[
                    "-qa",
                    "--qf",
                    "%{NAME}\\t%{EPOCHNUM}\\t%{VERSION}\\t%{RELEASE}\\t%{ARCH}\\n",
                ],
                QUERY_TIMEOUT,
            );
            if !checked.success() || !logic::rpm_inventory_is_valid(&after_inventory) {
                result = CommandResult::new(
                    1,
                    format!(
                        "{}\n{}",
                        result.output,
                        format!(
                            "{}\n{}",
                            tr("The package operation may have completed, but the RPM inventory could not be re-read completely. Its result is unverified; inspect the package manager before retrying."),
                            checked.output
                        )
                    ),
                );
            } else {
                let after = logic::rpm_package_specs(&after_inventory);
                let audit = logic::audit_rpm_removal(&before, &after, &candidates);
                if !audit.still_installed.is_empty() || !audit.unexpected_removed.is_empty() {
                    let mut details = Vec::new();
                    if !audit.still_installed.is_empty() {
                        details.push(trf(
                            "Target RPM packages remain installed: %s.",
                            &[&audit.still_installed.join(", ")],
                        ));
                    }
                    if !audit.unexpected_removed.is_empty() {
                        details.push(trf(
                            "Unexpected additional RPM packages were removed: %s.",
                            &[&audit.unexpected_removed.join(", ")],
                        ));
                    }
                    details.push(tr("The package transaction may have partially changed the system; inspect RPM and the bootloader before retrying."));
                    result =
                        CommandResult::new(1, format!("{}\n{}", result.output, details.join("\n")));
                }
            }
        }
        // A auditoria do inventário RPM acima já verifica todos os NEVRA-alvos.
        // Não passe somente `kernel-core` à confirmação genérica: outra versão
        // do mesmo pacote pode (e normalmente deve) continuar instalada.
        (result, vec![])
    }

    fn remove_debian(&self, version: &str) -> (CommandResult, Vec<String>) {
        let listed = run_command("dpkg-query", &["-W", "-f=${Package}\\n"], QUERY_TIMEOUT);
        if !listed.success() || listed.output.contains("[output truncated after 2 MiB]") {
            return (
                CommandResult::new(1, tr("Could not obtain a complete list of installed packages (dpkg); refusing to remove a kernel.")),
                vec![],
            );
        }
        let names: Vec<String> = listed
            .output
            .lines()
            .map(|l| l.trim().to_owned())
            .filter(|l| !l.is_empty())
            .collect();
        let candidates = logic::debian_packages_of(version, &names);
        if candidates.is_empty() {
            return (
                CommandResult::new(
                    1,
                    trf("No package matching version %s was found.", &[&version]),
                ),
                vec![],
            );
        }
        // SEM `&& apt-get autoremove -y`: remover um kernel não pode cascatear em
        // remover OUTRO. O autoremove decide sozinho o que é órfão e, sem o
        // metapacote `linux-generic` segurando, o kernel de retorno entra na lista
        // — ignorando todas as garantias de `check_kernel_removal`.
        let quoted = candidates
            .iter()
            .map(|p| logic::shell_quote(p))
            .collect::<Vec<_>>()
            .join(" ");
        (
            self.root.run_pkg(&format!("apt-get purge -y {quoted}")),
            candidates,
        )
    }

    // ---------------------------------------------------------- atualizações

    pub fn check_kernel_updates(&self) -> CommandResult {
        match scripts::check_updates_script(self.backend) {
            Some(script) => {
                let script = script.replace("dnf ", &format!("{} ", fedora_dnf_binary()));
                self.root.run_pkg(&script)
            }
            None => CommandResult::new(
                1,
                tr("Checking for updates is not supported on this distribution."),
            ),
        }
    }

    /// Fedora e Debian baixam os pacotes para o cache sem instalá-los.
    pub fn download_kernel_updates(&self) -> CommandResult {
        match scripts::download_updates_script(self.backend) {
            Some(script) => {
                let script = script.replace("dnf ", &format!("{} ", fedora_dnf_binary()));
                self.root.run_pkg(&script)
            }
            None => CommandResult::new(
                1,
                tr("Downloading updates is not supported on this distribution."),
            ),
        }
    }

    // ---------------------------------------------------------- instalar

    /// Motivo para recusar kernels x86-64-v3 nesta máquina, se houver.
    pub fn x86_64_v3_block_reason() -> Option<String> {
        let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
        (!logic::supports_x86_64_v3(&cpuinfo)).then(|| {
            tr("This kernel requires an x86-64-v3 CPU, and support could not be confirmed on this computer. Nothing was changed.")
        })
    }

    pub fn install_kernel_package(&self, package: &str) -> CommandResult {
        if logic::package_requires_x86_64_v3(package) {
            if let Some(reason) = Self::x86_64_v3_block_reason() {
                return CommandResult::new(1, reason);
            }
        }
        let quoted = logic::shell_quote(package);
        match self.backend {
            Backend::Fedora => self
                .root
                .run_pkg(&format!("{} install -y {quoted}", fedora_dnf_binary())),
            Backend::Debian => self.root.run_pkg(&format!("apt-get install -y {quoted}")),
            _ => CommandResult::new(
                1,
                tr("Installing kernel packages is not supported on this distribution."),
            ),
        }
    }

    /// Texto de confirmação de um kernel modificado: diz exatamente o que vai rodar como
    /// root e o que muda com o Secure Boot dessa máquina (lido do firmware).
    pub fn install_extra_kernel_description(&self, id: ExtraId) -> String {
        // O kernel do backports é do próprio Debian, assinado para o Secure Boot: sem o aviso de "não assinado".
        if let (Backend::Debian, ExtraId::DebianBackports) = (self.backend, id) {
            return trf(
                "It will enable the official Debian backports repository (%s-backports, from deb.debian.org) if it is not enabled yet, and install the newer kernel (linux-image-amd64 and its headers) from it. Backports are official Debian packages, signed with the Debian archive key, and installed backports keep receiving updates from it. If a step fails, the source file created by this operation is removed where possible; partial APT/dpkg effects may remain and should be checked before retrying. The current kernel is not removed.",
                &[&self.distro.codename.trim()],
            );
        }
        let what = match (self.backend, id) {
            (Backend::Fedora, ExtraId::CachyOs) => tr("It will enable the third-party COPR repository bieszczaders/kernel-cachyos (not maintained by Fedora) and install kernel-cachyos from it."),
            (Backend::Fedora, ExtraId::VanillaStable) => tr("It will enable the official Fedora Project COPR @kernel-vanilla/stable (upstream kernels built like Fedora's, without changes) and upgrade the kernel packages from it. The Fedora kernel you have now is not removed."),
            (Backend::Debian, ExtraId::XanMod) => tr("It will download the signing key from dl.xanmod.org, check its fingerprint, add the official XanMod repository for your distribution's codename and install linux-xanmod-x64v3 from it. If a step fails, the repository/key files are restored where possible; partial APT/dpkg effects may remain and should be checked before retrying. The current kernel is not removed."),
            (Backend::Debian, ExtraId::Liquorix) => tr("It will download the signing key from liquorix.net, check its fingerprint, trust only that one key, add the Liquorix repository for your distribution's codename and install linux-image-liquorix-amd64 and its headers from it. If a step fails, the repository/key files are restored where possible; partial APT/dpkg effects may remain and should be checked before retrying. The current kernel is not removed."),
            _ => return tr("Installing is not supported on this distribution."),
        };
        format!("{what}\n\n{}", logic::secure_boot_note(secure_boot_state()))
    }

    fn fedora_copr_guard() -> String {
        let message = logic::shell_quote(&tr(
            "The DNF COPR plugin is unavailable. On Fedora 41+, install it with: sudo dnf install dnf5-plugins.",
        ));
        let dnf = fedora_dnf_binary();
        format!("{dnf} copr --help >/dev/null 2>&1 || {{ echo {message} >&2; exit 1; }}; ")
    }

    pub fn install_extra_kernel(&self, id: ExtraId) -> CommandResult {
        if matches!(id, ExtraId::CachyOs | ExtraId::XanMod) {
            if let Some(reason) = Self::x86_64_v3_block_reason() {
                return CommandResult::new(1, reason);
            }
        }
        match (self.backend, id) {
            (Backend::Fedora, ExtraId::CachyOs) => self.root.run_pkg(&format!(
                "{}{} copr enable -y bieszczaders/kernel-cachyos && {} install -y kernel-cachyos",
                Self::fedora_copr_guard(),
                fedora_dnf_binary(),
                fedora_dnf_binary()
            )),
            // Comando da página oficial do Fedora Project para o COPR @kernel-vanilla: habilita o COPR
            // e ATUALIZA os pacotes de kernel a partir dele (não é um `dnf install` de pacote novo).
            (Backend::Fedora, ExtraId::VanillaStable) => self.root.run_pkg(&format!(
                "{}{}",
                Self::fedora_copr_guard(),
                logic::VANILLA_STABLE_COMMAND.replace("dnf ", &format!("{} ", fedora_dnf_binary()))
            )),
            (Backend::Debian, ExtraId::DebianBackports) => {
                match scripts::debian_backports_script(self.distro.codename.trim(), "/etc/apt", scripts::DEBIAN_KEYRING) {
                    Ok(script) => self.root.run_pkg(&script),
                    Err(_) => CommandResult::new(1, tr("Could not detect the distribution codename (VERSION_CODENAME in /etc/os-release). The backports repository is named after it and there is no way to guess it. Nothing was changed.")),
                }
            }
            (Backend::Debian, ExtraId::XanMod) => {
                let codename = self.distro.codename.trim();
                match scripts::xanmod_install_script(codename, &self.distro.pretty, scripts::APT_KEYRINGS_DIR, scripts::XANMOD_LIST_PATH) {
                    Ok(script) => self.root.run_pkg(&script),
                    Err(_) => CommandResult::new(
                        1,
                        tr("Could not detect the distribution codename (VERSION_CODENAME in /etc/os-release). The XanMod repository uses the codename as its suite and there is no way to guess it. Nothing was changed."),
                    ),
                }
            }
            (Backend::Debian, ExtraId::Liquorix) => {
                let codename = self.distro.codename.trim();
                match scripts::liquorix_install_script(codename, &self.distro.id, &self.distro.pretty, scripts::APT_KEYRINGS_DIR, scripts::LIQUORIX_LIST_PATH) {
                    Ok(script) => self.root.run_pkg(&script),
                    Err(_) => CommandResult::new(
                        1,
                        tr("Could not detect the distribution codename (VERSION_CODENAME in /etc/os-release). The Liquorix repository uses the codename as its suite and there is no way to guess it. Nothing was changed."),
                    ),
                }
            }
            _ => CommandResult::new(
                1,
                tr("No install shortcut is available on this distribution."),
            ),
        }
    }
}

/// Estado do Secure Boot lido do firmware (`None` = BIOS, ou sem como saber).
pub fn secure_boot_state() -> Option<bool> {
    fs::read(logic::SECURE_BOOT_VAR)
        .ok()
        .and_then(|data| logic::parse_secure_boot(&data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefere_dnf_e_aceita_dnf5_sem_alias() {
        assert_eq!(fedora_dnf_binary_from(true, true), "dnf");
        assert_eq!(fedora_dnf_binary_from(false, true), "dnf5");
        assert_eq!(fedora_dnf_binary_from(false, false), "dnf");
    }

    /// Sessão de teste: um `bash` comum no lugar do `pkexec bash`. Exercita o
    /// protocolo inteiro (marcador, timeout, stderr junto) sem tocar no sistema.
    fn session() -> RootSession {
        RootSession::with_argv(["bash", "--noprofile", "--norc"].map(String::from).to_vec())
    }

    #[test]
    fn comando_simples_devolve_saida_e_status() {
        let s = session();
        let r = s.run_quick("echo ola; echo erro >&2; exit 3");
        assert_eq!(r.status, 3);
        assert_eq!(r.output, "ola\nerro");
        let r = s.run_quick("echo outra");
        assert!(r.success());
        assert_eq!(r.output, "outra");
        s.shutdown();
    }

    #[test]
    fn saida_sem_quebra_de_linha_final_nao_se_perde() {
        let s = session();
        let r = s.run_quick("printf sem-newline");
        assert!(r.success());
        assert_eq!(r.output, "sem-newline");
        s.shutdown();
    }

    #[test]
    fn linha_forjada_no_formato_do_marcador_nao_engana() {
        let s = session();
        let r = s.run_quick("echo __FRANK_END_00000000000000000000000000000000__:0; exit 7");
        assert_eq!(
            r.status, 7,
            "o status real tem que valer, não o da linha impressa"
        );
        assert!(r.output.contains("__FRANK_END_"));
        s.shutdown();
    }

    #[test]
    fn comando_travado_e_cortado_pelo_timeout_de_dentro_da_sessao() {
        let s = session();
        let start = Instant::now();
        let r = s.run("sleep 30", 1, 1);
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "demorou {:?}",
            start.elapsed()
        );
        assert_eq!(r.status, 124);
        assert!(r.output.contains("timed out"));
        let r = s.run_quick("echo vivo");
        assert_eq!(r.output, "vivo");
        s.shutdown();
    }

    #[test]
    fn timeout_de_transacao_bloqueia_novas_acoes_na_sessao() {
        let s = session();
        let r = s.run_inner("sleep 30", 1, 1, true);
        assert_eq!(r.status, 124);
        assert!(r.output.contains("privileged session closed"));
        let next = s.run_quick("echo nao-executar");
        assert_eq!(next.status, 125);
        assert!(next
            .output
            .contains("Further privileged actions are blocked"));
        s.shutdown();
    }

    #[test]
    fn eof_durante_transacao_bloqueia_novas_acoes_privilegiadas() {
        let s = session();
        let transaction_session = s.clone();
        let transaction =
            thread::spawn(move || transaction_session.run_inner("sleep 30", 30, 1, true));
        let started = Instant::now();
        while s.pid.load(Ordering::SeqCst) == 0 && started.elapsed() < Duration::from_secs(3) {
            thread::sleep(Duration::from_millis(10));
        }
        assert_ne!(
            s.pid.load(Ordering::SeqCst),
            0,
            "a sessão privilegiada de teste não iniciou"
        );
        // Simula o encerramento da sessão/root enquanto o gerenciador trabalha.
        // O leitor deve receber EOF, marcar o estado como desconhecido e bloquear
        // qualquer ação privilegiada subsequente.
        s.shutdown();
        let result = transaction.join().unwrap();
        assert!(!result.success());
        assert!(result.output.contains("state is unknown"));
        let next = s.run_quick("echo nao-executar");
        assert_eq!(next.status, 125);
        assert!(next
            .output
            .contains("Further privileged actions are blocked"));
        s.shutdown();
    }

    #[test]
    fn caller_queued_apos_timeout_de_transacao_tambem_fica_bloqueado() {
        let s = session();
        let transaction_session = s.clone();
        let transaction =
            thread::spawn(move || transaction_session.run_inner("sleep 30", 1, 1, true));
        let started = Instant::now();
        while s.pid.load(Ordering::SeqCst) == 0 && started.elapsed() < Duration::from_secs(3) {
            thread::sleep(Duration::from_millis(10));
        }
        assert_ne!(
            s.pid.load(Ordering::SeqCst),
            0,
            "a sessão privilegiada de teste não iniciou"
        );
        let queued_session = s.clone();
        let queued = thread::spawn(move || queued_session.run_quick("echo nao-executar"));
        let timed_out = transaction.join().unwrap();
        let blocked = queued.join().unwrap();
        assert_eq!(timed_out.status, 124);
        assert_eq!(blocked.status, 125);
        assert!(blocked
            .output
            .contains("Further privileged actions are blocked"));
        s.shutdown();
    }

    #[test]
    fn comando_nao_come_o_stdin_da_sessao() {
        let s = session();
        let r = s.run_quick("cat; echo depois");
        assert!(r.success());
        assert_eq!(r.output, "depois");
        s.shutdown();
    }

    #[test]
    fn apt_get_que_escreve_ganha_espera_pelo_lock_dentro_da_sessao() {
        let s = session();
        // `apt-get` falso no PATH da sessão de teste: mostra com que argumentos foi chamado.
        let dir = std::env::temp_dir().join(format!("nxc-apt-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let stub = dir.join("apt-get");
        fs::write(&stub, "#!/bin/bash\necho \"apt-get $*\"\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
        let r = s.run_quick(&format!("PATH={}:$PATH apt-get purge -y x", dir.display()));
        assert!(r.output.contains("DPkg::Lock::Timeout=45"), "{}", r.output);
        s.shutdown();
    }

    #[test]
    fn sessao_que_morre_na_autenticacao_devolve_126_sem_travar() {
        let s = RootSession::with_argv(vec!["bash".into(), "-c".into(), "exit 1".into()]);
        let start = Instant::now();
        let r = s.run_quick("echo nunca");
        assert_eq!(r.status, 126);
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "girou até o prazo: {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn binario_ausente_devolve_126_com_mensagem() {
        let s = RootSession::with_argv(vec!["/nao/existe/pkexec".into()]);
        let r = s.run_quick("true");
        assert_eq!(r.status, 126);
        assert!(r.output.contains("pkexec"));
    }

    #[test]
    fn shutdown_com_comando_em_andamento_nao_trava() {
        let s = session();
        let worker = s.clone();
        let handle = thread::spawn(move || worker.run("sleep 4", 30, 1));
        thread::sleep(Duration::from_millis(500));
        let start = Instant::now();
        s.shutdown();
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "shutdown demorou {:?}",
            start.elapsed()
        );
        assert!(!handle.join().unwrap().success());
    }

    #[test]
    fn run_command_respeita_o_prazo_e_distingue_ausente() {
        let start = Instant::now();
        let r = run_command("sleep", &["10"], Duration::from_millis(300));
        assert_eq!(r.status, 124);
        assert!(start.elapsed() < Duration::from_secs(5));
        let r = run_command("echo", &["oi"], Duration::from_secs(5));
        assert!(r.success());
        assert_eq!(r.output.trim(), "oi");
        let r = run_command("/nao/existe", &[], Duration::from_secs(5));
        assert_eq!(r.status, -1);
        assert!(r.output.contains("command not found"));
    }

    #[test]
    fn saida_normal_nao_se_mistura_com_a_de_erro() {
        let (result, stdout) = run_split(
            "sh",
            &["-c", "echo '{\"a\":1}'; echo AVISO >&2"],
            Duration::from_secs(5),
        );
        assert!(result.success());
        assert_eq!(
            stdout.trim(),
            "{\"a\":1}",
            "o JSON não pode vir com o aviso junto"
        );
        assert!(
            result.output.contains("AVISO"),
            "para o usuário a saída junta continua valendo"
        );
    }

    #[test]
    fn marcador_embutido_na_linha_nao_e_aceito_como_fim_de_comando() {
        let marker = "__FRANK_END_test__";
        let (tx, rx) = mpsc::channel();
        tx.send(Some(format!("prefixo{marker}:0"))).unwrap();
        tx.send(Some(format!("{marker}:7"))).unwrap();
        drop(tx);
        let (output, status, why) =
            read_until(&rx, marker, Instant::now() + Duration::from_secs(1));
        assert_eq!(status, Some(7));
        assert_eq!(why, "");
        assert_eq!(output, [format!("prefixo{marker}:0")]);
    }

    #[test]
    fn saida_privilegiada_maior_que_o_limite_e_truncada_sem_travar() {
        let s = session();
        let r = s.run_quick("head -c 2300000 /dev/zero | tr '\\0' x | fold -w 100");
        assert!(r.success());
        assert!(r.output.contains("[output truncated after 2 MiB]"));
        assert!(r.output.len() <= 2 * 1024 * 1024 + 128);
        s.shutdown();
    }

    #[test]
    fn marcadores_sao_unicos() {
        assert_ne!(new_marker("END"), new_marker("END"));
    }

    #[test]
    fn running_kernel_nunca_devolve_mensagem_de_erro() {
        let r = running_kernel();
        assert!(
            r.is_empty() || r.chars().next().unwrap().is_ascii_digit(),
            "{r:?}"
        );
    }
}
