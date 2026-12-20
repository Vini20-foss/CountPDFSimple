//! Transporte Windows (`docs/manual/src/desenvolvimento/arquitetura.md`).
//!
//! O renderizador roda num AppContainer e não consegue abrir o processo da GUI, então é sempre a
//! GUI (o *broker*) quem move handles, como no sandbox do Chromium:
//!
//! - **Canal:** dois pipes anônimos, um por sentido. Sem nome no namespace, ninguém mais se
//!   conecta. Cada quadro tem cabeçalho `[u32 tamanho][u64 anexo]` (little-endian) e o tamanho é
//!   conferido contra o buffer do receptor **antes** de ler o corpo. Quadro grande demais encerra
//!   o canal (falha fechada), não aloca nada.
//! - **Anexo:** o número de um handle **no processo de destino**. GUI → renderizador:
//!   [`duplicar_para`] antes de enviar. Renderizador → GUI: o renderizador manda o número do
//!   handle dele e a GUI o puxa com [`puxar_de`] (`DUPLICATE_CLOSE_SOURCE`).
//! - **Seção:** bitmaps e textos vão numa seção de memória anônima. A GUI mapeia só para leitura,
//!   confere o tamanho declarado contra o tamanho real da vista e **copia** para memória própria
//!   ([`copiar_secao`]). O renderizador pode continuar escrevendo na seção, mas só muda pixels que
//!   ele já controla; a cópia é a única coisa que a GUI usa. Um handle que não seja seção falha no
//!   mapeamento.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::ptr;

use windows_sys::Win32::Foundation::{
    DUPLICATE_CLOSE_SOURCE, DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_TYPE_DISK, GetFileType, ReadFile, SECURITY_ANONYMOUS, WriteFile,
};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEM_COMMIT, MEMORY_BASIC_INFORMATION,
    MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_GUARD, PAGE_NOACCESS, PAGE_READWRITE,
    UnmapViewOfFile, VirtualQuery,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::ProcessStatus::K32GetMappedFileNameW;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

/// Acesso com que a GUI entrega o PDF ao renderizador: leitura, nada mais.
pub use windows_sys::Win32::Storage::FileSystem::FILE_GENERIC_READ as ACESSO_LEITURA_ARQUIVO;
/// Acesso com que o renderizador entrega uma seção à GUI: só mapear para leitura.
pub use windows_sys::Win32::System::Memory::FILE_MAP_READ as ACESSO_LEITURA_SECAO;

/// Cabeçalho do quadro: tamanho do corpo (`u32`) + anexo (`u64`, 0 = nenhum).
pub const CABECALHO_QUADRO: usize = 12;

/// Uma ponta do canal: lê de um pipe e escreve no outro.
#[derive(Debug)]
pub struct Canal {
    leitura: OwnedHandle,
    escrita: OwnedHandle,
}

/// Cria os dois pipes e devolve as duas pontas. A segunda vai para o renderizador (herdada só
/// por `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`); nenhum handle nasce herdável.
pub fn par() -> io::Result<(Canal, Canal)> {
    let (a_le, b_escreve) = pipe()?;
    let (b_le, a_escreve) = pipe()?;
    Ok((
        Canal {
            leitura: a_le,
            escrita: a_escreve,
        },
        Canal {
            leitura: b_le,
            escrita: b_escreve,
        },
    ))
}

fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let mut leitura: HANDLE = ptr::null_mut();
    let mut escrita: HANDLE = ptr::null_mut();
    // SAFETY: ponteiros válidos para receber os handles; atributos nulos = não herdáveis.
    let ok = unsafe { CreatePipe(&mut leitura, &mut escrita, ptr::null(), 0) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: CreatePipe devolveu dois handles novos, de posse exclusiva nossa.
    unsafe {
        Ok((
            OwnedHandle::from_raw_handle(leitura as RawHandle),
            OwnedHandle::from_raw_handle(escrita as RawHandle),
        ))
    }
}

impl Canal {
    /// Monta a ponta a partir de handles herdados (lado do renderizador).
    ///
    /// # Safety
    /// Os dois valores precisam ser handles de pipe abertos, de posse exclusiva de quem chama.
    pub unsafe fn de_handles(leitura: RawHandle, escrita: RawHandle) -> Self {
        // SAFETY: garantido por quem chama.
        unsafe {
            Canal {
                leitura: OwnedHandle::from_raw_handle(leitura),
                escrita: OwnedHandle::from_raw_handle(escrita),
            }
        }
    }

    /// Ponta do renderizador: lê pedidos do stdin e escreve respostas no stdout, que a GUI
    /// ligou aos pipes ao criar o processo. Nada mais no renderizador escreve no stdout; se
    /// algo escrevesse, o quadro sairia inválido e a GUI encerraria o canal (falha fechada).
    pub fn de_stdio() -> io::Result<Self> {
        use std::os::windows::io::AsHandle;
        Ok(Canal {
            leitura: io::stdin().as_handle().try_clone_to_owned()?,
            escrita: io::stdout().as_handle().try_clone_to_owned()?,
        })
    }

    /// Separa as duas pontas (a GUI passa as do renderizador como stdin/stdout dele).
    pub fn em_handles(self) -> (OwnedHandle, OwnedHandle) {
        (self.leitura, self.escrita)
    }

    /// Handles crus das duas pontas (para a lista de herança na criação do processo).
    pub fn handles(&self) -> (RawHandle, RawHandle) {
        (self.leitura.as_raw_handle(), self.escrita.as_raw_handle())
    }

    /// Envia um quadro inteiro. `anexo` é o número de um handle **no processo de destino**.
    pub fn enviar(&self, dados: &[u8], anexo: Option<u64>) -> io::Result<()> {
        let tamanho = u32::try_from(dados.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "quadro grande demais"))?;
        // Cópia de tamanho exato (sem realocação) e zerada no fim: o quadro pode levar a senha
        // do documento.
        let mut quadro =
            zeroize::Zeroizing::new(Vec::with_capacity(CABECALHO_QUADRO + dados.len()));
        quadro.extend_from_slice(&tamanho.to_le_bytes());
        quadro.extend_from_slice(&anexo.unwrap_or(0).to_le_bytes());
        quadro.extend_from_slice(dados);
        escrever_tudo(&self.escrita, &quadro)
    }

    /// Recebe um quadro em `buf`. Devolve o tamanho do corpo e o anexo (número do handle no
    /// processo de **origem**, quando veio do renderizador; ver [`puxar_de`]).
    ///
    /// Corpo maior que `buf` é erro e o canal deve ser descartado: o restante do quadro não é
    /// lido e nada é alocado.
    pub fn receber(&self, buf: &mut [u8]) -> io::Result<(usize, Option<u64>)> {
        let mut cabecalho = [0u8; CABECALHO_QUADRO];
        ler_exato(&self.leitura, &mut cabecalho)?;
        let tamanho = u32::from_le_bytes(cabecalho[..4].try_into().expect("4 bytes")) as usize;
        let anexo = u64::from_le_bytes(cabecalho[4..].try_into().expect("8 bytes"));
        if tamanho > buf.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("quadro de {tamanho} bytes excede o buffer de {}", buf.len()),
            ));
        }
        ler_exato(&self.leitura, &mut buf[..tamanho])?;
        Ok((tamanho, (anexo != 0).then_some(anexo)))
    }
}

fn escrever_tudo(h: &OwnedHandle, mut dados: &[u8]) -> io::Result<()> {
    while !dados.is_empty() {
        let pedaco = u32::try_from(dados.len()).unwrap_or(u32::MAX);
        let mut escritos = 0u32;
        // SAFETY: handle de pipe válido; buffer válido por `pedaco` bytes; sem overlapped.
        let ok = unsafe {
            WriteFile(
                h.as_raw_handle() as HANDLE,
                dados.as_ptr(),
                pedaco,
                &mut escritos,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if escritos == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        dados = &dados[escritos as usize..];
    }
    Ok(())
}

fn ler_exato(h: &OwnedHandle, mut buf: &mut [u8]) -> io::Result<()> {
    while !buf.is_empty() {
        let pedaco = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        let mut lidos = 0u32;
        // SAFETY: handle de pipe válido; buffer gravável por `pedaco` bytes; sem overlapped.
        let ok = unsafe {
            ReadFile(
                h.as_raw_handle() as HANDLE,
                buf.as_mut_ptr(),
                pedaco,
                &mut lidos,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if lidos == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        buf = &mut buf[lidos as usize..];
    }
    Ok(())
}

/// Duplica `h` para dentro de `processo` com exatamente `acesso` (nada de `SAME_ACCESS`) e
/// devolve o número do handle **lá**. Usado pela GUI para entregar o PDF só com leitura.
pub fn duplicar_para(
    processo: BorrowedHandle<'_>,
    h: BorrowedHandle<'_>,
    acesso: u32,
) -> io::Result<u64> {
    let mut alvo: HANDLE = ptr::null_mut();
    // SAFETY: handles válidos emprestados; `alvo` recebe o valor no outro processo.
    let ok = unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            h.as_raw_handle() as HANDLE,
            processo.as_raw_handle() as HANDLE,
            &mut alvo,
            acesso,
            0,
            0,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(alvo as usize as u64)
}

/// Puxa o handle de número `valor` do `processo` para este, fechando-o lá
/// (`DUPLICATE_CLOSE_SOURCE`). Usado pela GUI para receber seções do renderizador.
///
/// O valor vem de processo não confiável: pode não existir ou ser de outro tipo. A primeira
/// hipótese falha aqui; a segunda falha em [`copiar_secao`].
pub fn puxar_de(processo: BorrowedHandle<'_>, valor: u64) -> io::Result<OwnedHandle> {
    let mut nosso: HANDLE = ptr::null_mut();
    // SAFETY: `processo` é um handle válido com PROCESS_DUP_HANDLE; `valor` é só um número
    // interpretado no outro processo pelo kernel, que o valida.
    let ok = unsafe {
        DuplicateHandle(
            processo.as_raw_handle() as HANDLE,
            valor as usize as HANDLE,
            GetCurrentProcess(),
            &mut nosso,
            0,
            0,
            DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: DuplicateHandle criou um handle novo neste processo, de posse nossa.
    Ok(unsafe { OwnedHandle::from_raw_handle(nosso as RawHandle) })
}

/// Seção de memória anônima (no arquivo de paginação), do lado de quem escreve (renderizador).
#[derive(Debug)]
pub struct Secao {
    handle: OwnedHandle,
    tamanho: usize,
}

impl Secao {
    pub fn criar(tamanho: usize) -> io::Result<Self> {
        if tamanho == 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seção vazia"));
        }
        let t = tamanho as u64;
        // SAFETY: seção anônima (INVALID_HANDLE_VALUE), sem nome, atributos padrão.
        let h = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                ptr::null(),
                PAGE_READWRITE,
                (t >> 32) as u32,
                t as u32,
                ptr::null(),
            )
        };
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: handle novo, de posse nossa.
        let handle = unsafe { OwnedHandle::from_raw_handle(h as RawHandle) };
        Ok(Secao { handle, tamanho })
    }

    pub fn handle(&self) -> &OwnedHandle {
        &self.handle
    }

    pub fn tamanho(&self) -> usize {
        self.tamanho
    }

    /// Escreve `dados` no início da seção.
    pub fn escrever(&self, dados: &[u8]) -> io::Result<()> {
        if dados.len() > self.tamanho {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "dados maiores que a seção",
            ));
        }
        let mut vista = self.mapear_para_escrita()?;
        vista.as_mut()[..dados.len()].copy_from_slice(dados);
        Ok(())
    }

    /// Vista gravável dos `tamanho` bytes da seção, independente do handle (o cairo desenha
    /// nela e a solta antes de a resposta sair).
    pub fn mapear_para_escrita(&self) -> io::Result<MapeamentoSecao> {
        let vista = Vista::mapear(&self.handle, FILE_MAP_WRITE)?;
        if vista.tamanho()? < self.tamanho {
            return Err(io::Error::other("vista menor que a seção"));
        }
        Ok(MapeamentoSecao {
            vista,
            tamanho: self.tamanho,
        })
    }

    /// Entrega o handle (para o renderizador mandar o número à GUI, que o puxa).
    pub fn into_handle(self) -> OwnedHandle {
        self.handle
    }
}

/// Vista gravável de uma seção; desmapeia no `Drop`.
pub struct MapeamentoSecao {
    vista: Vista,
    tamanho: usize,
}

impl AsMut<[u8]> for MapeamentoSecao {
    fn as_mut(&mut self) -> &mut [u8] {
        // SAFETY: a vista tem ao menos `tamanho` bytes graváveis (conferido em
        // `mapear_para_escrita`) e vive enquanto `self`; `&mut self` garante acesso único.
        unsafe { std::slice::from_raw_parts_mut(self.vista.base.cast::<u8>(), self.tamanho) }
    }
}

// SAFETY: a vista é memória do processo, sem afinidade de thread; o acesso é exclusivo via
// `&mut`. O cairo pode mover o dono para outra thread.
unsafe impl Send for MapeamentoSecao {}

/// Mapeia `secao` só para leitura, confere `declarado` contra o tamanho real da vista e contra
/// `maximo`, e devolve uma **cópia** dos `declarado` primeiros bytes.
pub fn copiar_secao(secao: &OwnedHandle, declarado: usize, maximo: usize) -> io::Result<Vec<u8>> {
    if declarado > maximo {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("seção declarada com {declarado} bytes, máximo {maximo}"),
        ));
    }
    let vista = Vista::mapear(secao, FILE_MAP_READ)?;
    let real = vista.tamanho_legivel()?;
    if declarado > real {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("seção declarada com {declarado} bytes, mas só {real} estão legíveis"),
        ));
    }
    let mut copia = vec![0u8; declarado];
    // SAFETY: a vista tem `real >= declarado` bytes legíveis até ser desmapeada (Drop, depois).
    // O outro processo pode escrever durante a cópia: o pior efeito são bytes misturados, que a
    // validação seguinte trata como dado qualquer.
    unsafe { ptr::copy_nonoverlapping(vista.base.cast::<u8>(), copia.as_mut_ptr(), declarado) };
    Ok(copia)
}

/// Vista mapeada de uma seção, desmapeada no `Drop`.
struct Vista {
    base: *mut c_void,
}

impl Vista {
    fn mapear(secao: &OwnedHandle, acesso: u32) -> io::Result<Self> {
        // SAFETY: handle válido; mapeia a seção inteira (tamanho 0) a partir do início.
        let vista: MEMORY_MAPPED_VIEW_ADDRESS =
            unsafe { MapViewOfFile(secao.as_raw_handle() as HANDLE, acesso, 0, 0, 0) };
        if vista.Value.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Vista { base: vista.Value })
    }

    /// Quantos bytes, a partir do início da vista, estão **confirmados** e legíveis.
    ///
    /// A seção vem de processo não confiável: uma seção `SEC_RESERVE` mapeia sem erro, mas ler
    /// uma página só reservada é violação de acesso (derrubaria a GUI). `VirtualQuery` devolve a
    /// sequência inicial de páginas com o mesmo estado; só uma sequência `MEM_COMMIT` conta. As
    /// páginas de uma vista não podem ser desconfirmadas pelo outro processo depois disso
    /// (`VirtualFree` recusa vistas mapeadas), então a resposta continua valendo na cópia.
    fn tamanho_legivel(&self) -> io::Result<usize> {
        // Seção apoiada em arquivo (o renderizador tem um handle de leitura do PDF e poderia
        // mandá-lo como "bitmap"): a leitura pode falhar no meio (`STATUS_IN_PAGE_ERROR`, por
        // exemplo com o PDF num compartilhamento de rede hostil) e derrubar a GUI. Bitmaps de
        // verdade são sempre seções anônimas, que não têm nome de arquivo.
        let mut nome = [0u16; 8];
        // SAFETY: `base` é o início de uma vista válida deste processo; o buffer tem 8 unidades.
        let n = unsafe {
            K32GetMappedFileNameW(
                GetCurrentProcess(),
                self.base,
                nome.as_mut_ptr(),
                nome.len() as u32,
            )
        };
        if n != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "seção apoiada em arquivo, não em memória",
            ));
        }
        let info = self.consultar()?;
        if info.State != MEM_COMMIT
            || info.Protect & (PAGE_NOACCESS | PAGE_GUARD) != 0
            || info.Protect == 0
        {
            return Ok(0);
        }
        Ok(info.RegionSize)
    }

    /// Tamanho real da região mapeada (múltiplo da página; ≥ o tamanho da seção).
    fn tamanho(&self) -> io::Result<usize> {
        Ok(self.consultar()?.RegionSize)
    }

    fn consultar(&self) -> io::Result<MEMORY_BASIC_INFORMATION> {
        let mut info = std::mem::MaybeUninit::<MEMORY_BASIC_INFORMATION>::uninit();
        // SAFETY: `base` é o início de uma vista válida; `info` tem o tamanho da estrutura.
        let n = unsafe {
            VirtualQuery(
                self.base,
                info.as_mut_ptr(),
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if n == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: VirtualQuery preencheu a estrutura.
        Ok(unsafe { info.assume_init() })
    }
}

impl Drop for Vista {
    fn drop(&mut self) {
        // SAFETY: desfaz exatamente o mapeamento criado em `mapear`.
        unsafe {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.base });
        }
    }
}

/// Encerra o processo (o vigia de timeout da GUI usa contra um renderizador travado).
pub fn encerrar_processo(processo: BorrowedHandle<'_>) -> io::Result<()> {
    // SAFETY: handle de processo válido emprestado, com PROCESS_TERMINATE.
    if unsafe { TerminateProcess(processo.as_raw_handle() as HANDLE, 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Abre, só para leitura, o PDF que o usuário escolheu, sem deixar o caminho virar outra coisa.
///
/// Um caminho chega pela linha de comando (associação de arquivo, atalho, link) e no Windows
/// pode não ser arquivo:
/// - `\\.\pipe\x` ou `\\servidor\pipe\x` conecta num *named pipe*. Com a abertura padrão, quem
///   serve o pipe pode se passar pelo usuário (`ImpersonateNamedPipeClient`).
/// - `\\.\COM1`, `CON`, `\\?\GLOBALROOT\…` abrem dispositivos.
///
/// Recusa o espaço de dispositivos e o compartilhamento `pipe` antes de abrir. Abre com QoS
/// anônimo (`SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS`): o que ainda escapar não consegue se
/// passar pelo usuário. Exige `FILE_TYPE_DISK` no fim. Pasta de rede (`\\servidor\pasta\x.pdf`)
/// continua valendo: é escolha do usuário.
pub fn abrir_documento(caminho: &std::path::Path) -> io::Result<std::fs::File> {
    recusar_caminho_de_dispositivo(caminho)?;
    let arquivo = abrir_sem_representacao(caminho)?;
    // SAFETY: handle válido do arquivo aberto acima.
    let tipo = unsafe { GetFileType(arquivo.as_raw_handle() as HANDLE) };
    if tipo != FILE_TYPE_DISK {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "o caminho não é um arquivo em disco",
        ));
    }
    Ok(arquivo)
}

fn recusar_caminho_de_dispositivo(caminho: &std::path::Path) -> io::Result<()> {
    use std::path::{Component, Prefix};
    let recusa = |motivo: &str| {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            motivo.to_string(),
        ))
    };
    if let Some(Component::Prefix(p)) = caminho.components().next() {
        match p.kind() {
            Prefix::DeviceNS(_) => return recusa("caminho de dispositivo (\\\\.\\)"),
            Prefix::Verbatim(_) => return recusa("caminho literal fora de disco (\\\\?\\)"),
            Prefix::UNC(_, compartilhamento) | Prefix::VerbatimUNC(_, compartilhamento)
                if compartilhamento.eq_ignore_ascii_case("pipe") =>
            {
                return recusa("named pipe remoto");
            }
            _ => {}
        }
    }
    Ok(())
}

/// Hoje só lemos, e o Windows só deixa o servidor de um pipe se passar pelo cliente depois de
/// ler algo dele (erro 1368): ler sozinho já não é explorável. O QoS anônimo fica como defesa
/// para quando algum código passar a escrever.
fn opcoes_sem_representacao() -> std::fs::OpenOptions {
    use std::os::windows::fs::OpenOptionsExt;
    let mut opcoes = std::fs::OpenOptions::new();
    // O std acrescenta SECURITY_SQOS_PRESENT; SECURITY_ANONYMOUS é 0.
    opcoes.read(true).security_qos_flags(SECURITY_ANONYMOUS);
    opcoes
}

fn abrir_sem_representacao(caminho: &std::path::Path) -> io::Result<std::fs::File> {
    opcoes_sem_representacao().open(caminho)
}

/// O processo atual, para testes e para o renderizador usar como origem.
pub fn processo_atual() -> BorrowedHandle<'static> {
    // SAFETY: GetCurrentProcess devolve um pseudo-handle sempre válido, que não precisa fechar.
    unsafe { BorrowedHandle::borrow_raw(GetCurrentProcess() as RawHandle) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::AsHandle;
    use windows_sys::Win32::System::Threading::CreateEventW;

    /// Servidor de pipe hostil: espera um cliente, tenta se passar por ele e devolve o nível de
    /// representação obtido (`None` se nem conseguiu).
    fn servidor_de_pipe_hostil(nome: &str) -> std::thread::JoinHandle<Option<i32>> {
        use windows_sys::Win32::Security::{
            GetTokenInformation, RevertToSelf, TOKEN_QUERY, TokenImpersonationLevel,
        };
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, ImpersonateNamedPipeClient, PIPE_TYPE_BYTE,
            PIPE_WAIT,
        };
        use windows_sys::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};
        let amplo: Vec<u16> = nome.encode_utf16().chain(Some(0)).collect();
        // SAFETY: nome terminado em zero; pipe de entrada, uma instância.
        let pipe = unsafe {
            CreateNamedPipeW(
                amplo.as_ptr(),
                windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_WAIT,
                1,
                0,
                4096,
                0,
                ptr::null(),
            )
        };
        assert_ne!(pipe, INVALID_HANDLE_VALUE, "criar pipe");
        let pipe = pipe as usize;
        std::thread::spawn(move || {
            let pipe = pipe as HANDLE;
            // SAFETY: handle do pipe criado acima; o fio é dono dele até o fim.
            unsafe {
                ConnectNamedPipe(pipe, ptr::null_mut());
                // O Windows só deixa representar depois de ler algo do cliente.
                let mut byte = 0u8;
                let mut lidos = 0u32;
                ReadFile(pipe, &raw mut byte, 1, &mut lidos, ptr::null_mut());
                let nivel = if ImpersonateNamedPipeClient(pipe) != 0 {
                    let mut token: HANDLE = ptr::null_mut();
                    let mut nivel = -1i32;
                    let mut n = 0u32;
                    if OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut token) != 0 {
                        GetTokenInformation(
                            token,
                            TokenImpersonationLevel,
                            (&raw mut nivel).cast(),
                            4,
                            &mut n,
                        );
                        windows_sys::Win32::Foundation::CloseHandle(token);
                    }
                    RevertToSelf();
                    Some(nivel)
                } else {
                    eprintln!(
                        "servidor do pipe: representação falhou: {}",
                        io::Error::last_os_error()
                    );
                    None
                };
                windows_sys::Win32::Foundation::CloseHandle(pipe);
                nivel
            }
        })
    }

    /// `SecurityImpersonation` (2) ou `SecurityDelegation` (3): o servidor age como o usuário.
    const AGE_COMO_O_USUARIO: i32 = 2;

    /// Conecta no pipe com as opções dadas (mais escrita) e manda um byte: o pior caso, um
    /// cliente que escreve. Devolve o nível que o servidor conseguiu.
    fn representacao_com(nome: &str, mut opcoes: std::fs::OpenOptions) -> Option<i32> {
        let servidor = servidor_de_pipe_hostil(nome);
        // Sem cliente o servidor fica preso no ConnectNamedPipe: falha antes do join.
        let mut cliente = opcoes.write(true).open(nome).expect("conectar no pipe");
        std::io::Write::write_all(&mut cliente, b"x").expect("escrever no pipe");
        let nivel = servidor.join().expect("fio do servidor");
        drop(cliente);
        nivel
    }

    #[test]
    fn abertura_padrao_deixa_o_pipe_se_passar_pelo_usuario() {
        // Documenta o vetor: é por isso que `abrir_documento` não usa o padrão do std.
        let nome = format!(r"\\.\pipe\cps-teste-padrao-{}", std::process::id());
        let nivel = representacao_com(&nome, std::fs::OpenOptions::new());
        eprintln!("padrão do std: nível de representação obtido pelo servidor = {nivel:?}");
        assert!(
            nivel.is_some_and(|n| n >= AGE_COMO_O_USUARIO),
            "o std mudou o padrão? nível {nivel:?}"
        );
    }

    #[test]
    fn abertura_do_documento_nao_deixa_o_pipe_se_passar_pelo_usuario() {
        let nome = format!(r"\\.\pipe\cps-teste-anonimo-{}", std::process::id());
        let nivel = representacao_com(&nome, opcoes_sem_representacao());
        eprintln!("QoS anônimo: nível de representação obtido pelo servidor = {nivel:?}");
        assert!(
            nivel.is_none_or(|n| n < AGE_COMO_O_USUARIO),
            "o servidor do pipe agiu como o usuário (nível {nivel:?})"
        );
    }

    #[test]
    fn caminhos_de_dispositivo_e_pipe_sao_recusados_sem_abrir() {
        for c in [
            r"\\.\pipe\qualquer",
            r"\\.\COM1",
            r"\\.\PhysicalDrive0",
            r"\\?\GLOBALROOT\Device\Null",
            r"\\?\pipe\qualquer",
            r"\\servidor\pipe\qualquer",
            r"\\127.0.0.1\PIPE\qualquer",
            r"\\?\UNC\servidor\pipe\qualquer",
        ] {
            let e = abrir_documento(std::path::Path::new(c)).expect_err(c);
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{c}: {e}");
        }
    }

    #[test]
    fn dispositivo_por_nome_reservado_e_recusado_depois_de_abrir() {
        for c in ["NUL", "CONIN$", r"C:\qualquer\NUL"] {
            assert!(
                abrir_documento(std::path::Path::new(c)).is_err(),
                "{c} abriu"
            );
        }
    }

    #[test]
    fn arquivo_comum_abre_inclusive_com_caminho_literal() {
        let dir = std::env::temp_dir().join(format!("cps-abrir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("pasta");
        let caminho = dir.join("documento [1] ç.pdf");
        std::fs::write(&caminho, b"%PDF-1.4\n").expect("gravar");
        let literal = std::path::PathBuf::from(format!(r"\\?\{}", caminho.display()));
        for c in [&caminho, &literal] {
            let mut f = abrir_documento(c).unwrap_or_else(|e| panic!("{}: {e}", c.display()));
            let mut s = String::new();
            std::io::Read::read_to_string(&mut f, &mut s).expect("ler");
            assert_eq!(s, "%PDF-1.4\n");
        }
        std::fs::remove_dir_all(&dir).expect("limpar");
    }

    /// Seção hostil: só reservada (`SEC_RESERVE`), sem nenhuma página confirmada. Ler a vista
    /// dá violação de acesso; `copiar_secao` tem de recusar antes de tocar na memória.
    #[test]
    fn secao_so_reservada_e_recusada_sem_ler() {
        use windows_sys::Win32::System::Memory::SEC_RESERVE;
        const TAMANHO: usize = 1 << 20;
        // SAFETY: seção anônima reservada, sem nome.
        let h = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                ptr::null(),
                PAGE_READWRITE | SEC_RESERVE,
                0,
                TAMANHO as u32,
                ptr::null(),
            )
        };
        assert!(!h.is_null(), "{}", io::Error::last_os_error());
        // SAFETY: handle novo, de posse nossa.
        let secao = unsafe { OwnedHandle::from_raw_handle(h as RawHandle) };
        let erro = copiar_secao(&secao, 4096, TAMANHO).expect_err("tem de recusar");
        assert_eq!(erro.kind(), io::ErrorKind::InvalidData, "{erro}");
    }

    /// Seção apoiada num arquivo (o PDF, que o renderizador pode ler) não serve de bitmap.
    #[test]
    fn secao_apoiada_em_arquivo_e_recusada() {
        use windows_sys::Win32::System::Memory::PAGE_READONLY;
        let caminho = std::env::temp_dir().join(format!("cps-secao-{}.bin", std::process::id()));
        std::fs::write(&caminho, vec![0xABu8; 8192]).expect("gravar");
        let arquivo = std::fs::File::open(&caminho).expect("abrir");
        // SAFETY: handle de arquivo válido; seção só de leitura do arquivo inteiro.
        let h = unsafe {
            CreateFileMappingW(
                arquivo.as_raw_handle() as HANDLE,
                ptr::null(),
                PAGE_READONLY,
                0,
                0,
                ptr::null(),
            )
        };
        assert!(!h.is_null(), "{}", io::Error::last_os_error());
        // SAFETY: handle novo, de posse nossa.
        let secao = unsafe { OwnedHandle::from_raw_handle(h as RawHandle) };
        let erro = copiar_secao(&secao, 4096, 1 << 20).expect_err("tem de recusar");
        assert_eq!(erro.kind(), io::ErrorKind::InvalidData, "{erro}");
        drop(secao);
        drop(arquivo);
        let _ = std::fs::remove_file(&caminho);
    }

    /// Seção com só a primeira página confirmada: pedir mais que isso é recusado.
    #[test]
    fn secao_parcialmente_confirmada_so_vale_ate_onde_foi_confirmada() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, SEC_RESERVE, VirtualAlloc};
        const TAMANHO: usize = 1 << 20;
        // SAFETY: como acima.
        let h = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                ptr::null(),
                PAGE_READWRITE | SEC_RESERVE,
                0,
                TAMANHO as u32,
                ptr::null(),
            )
        };
        assert!(!h.is_null());
        // SAFETY: handle novo, de posse nossa.
        let secao = unsafe { OwnedHandle::from_raw_handle(h as RawHandle) };
        let vista = Vista::mapear(&secao, FILE_MAP_WRITE).expect("mapear");
        // SAFETY: confirma a primeira página da vista recém-mapeada.
        let p = unsafe { VirtualAlloc(vista.base, 4096, MEM_COMMIT, PAGE_READWRITE) };
        assert!(!p.is_null(), "{}", io::Error::last_os_error());
        drop(vista);
        assert_eq!(
            copiar_secao(&secao, 4096, TAMANHO).expect("1 página").len(),
            4096
        );
        assert!(copiar_secao(&secao, 8192, TAMANHO).is_err());
    }

    #[test]
    fn quadro_vai_e_volta_com_anexo() {
        let (a, b) = par().expect("par");
        a.enviar(b"ola", Some(0x1234)).expect("enviar");
        a.enviar(b"", None).expect("enviar vazio");
        let mut buf = [0u8; 64];
        assert_eq!(b.receber(&mut buf).expect("receber"), (3, Some(0x1234)));
        assert_eq!(&buf[..3], b"ola");
        assert_eq!(b.receber(&mut buf).expect("receber vazio"), (0, None));
        // E no outro sentido.
        b.enviar(b"resposta", None).expect("enviar");
        assert_eq!(a.receber(&mut buf).expect("receber").0, 8);
    }

    #[test]
    fn quadro_maior_que_o_buffer_e_recusado_sem_ler_o_corpo() {
        let (a, b) = par().expect("par");
        a.enviar(&[7u8; 100], None).expect("enviar");
        let mut pequeno = [0u8; 16];
        let erro = b.receber(&mut pequeno).expect_err("tem de recusar");
        assert_eq!(erro.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            pequeno, [0u8; 16],
            "nada do corpo pode ter sido escrito no buffer"
        );
    }

    #[test]
    fn cabecalho_forjado_com_tamanho_gigante_nao_aloca() {
        // Um renderizador hostil escreve um cabeçalho dizendo 4 GiB.
        let (a, b) = par().expect("par");
        let mut forjado = Vec::new();
        forjado.extend_from_slice(&u32::MAX.to_le_bytes());
        forjado.extend_from_slice(&0u64.to_le_bytes());
        escrever_tudo(&a.escrita, &forjado).expect("escrever");
        let mut buf = [0u8; 64];
        assert!(b.receber(&mut buf).is_err());
    }

    #[test]
    fn ponta_fechada_vira_erro_e_nao_trava() {
        let (a, b) = par().expect("par");
        drop(a);
        let mut buf = [0u8; 8];
        assert!(b.receber(&mut buf).is_err());
    }

    #[test]
    fn secao_e_copiada_e_o_tamanho_conferido() {
        let secao = Secao::criar(10_000).expect("criar");
        secao.escrever(b"pixels").expect("escrever");
        let h = secao.into_handle();
        let copia = copiar_secao(&h, 6, 1 << 20).expect("copiar");
        assert_eq!(copia, b"pixels");
        // Declarado acima do máximo do protocolo.
        assert!(copiar_secao(&h, 2 << 20, 1 << 20).is_err());
        // Declarado acima do tamanho real (arredondado para página, ainda bem menor que 1 MiB).
        assert!(copiar_secao(&h, 1 << 20, 4 << 20).is_err());
    }

    #[test]
    fn handle_que_nao_e_secao_falha_no_mapeamento() {
        // SAFETY: cria um evento sem nome; o handle passa a ser nosso.
        let evento = unsafe {
            OwnedHandle::from_raw_handle(CreateEventW(ptr::null(), 0, 0, ptr::null()) as RawHandle)
        };
        assert!(copiar_secao(&evento, 1, 1024).is_err());
    }

    #[test]
    fn puxar_handle_de_outro_processo_fecha_a_origem() {
        // Como no uso real: o handle mora em outro processo. `ping` existe em todo Windows e
        // fica parado o bastante; o handle de processo do std tem PROCESS_DUP_HANDLE.
        let mut filho = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("iniciar ping");
        let secao = Secao::criar(4096).expect("criar");
        secao.escrever(b"abc").expect("escrever");
        let acesso = FILE_MAP_READ | FILE_MAP_WRITE;
        let valor = duplicar_para(filho.as_handle(), secao.handle().as_handle(), acesso)
            .expect("duplicar para o filho");
        drop(secao);
        let puxado = puxar_de(filho.as_handle(), valor).expect("puxar");
        assert_eq!(copiar_secao(&puxado, 3, 4096).expect("copiar"), b"abc");
        // DUPLICATE_CLOSE_SOURCE fechou o handle no filho: puxar de novo falha.
        let segunda = puxar_de(filho.as_handle(), valor);
        let _ = filho.kill();
        let _ = filho.wait();
        assert!(segunda.is_err());
    }

    #[test]
    fn numero_de_handle_inventado_e_recusado() {
        assert!(puxar_de(processo_atual(), 0xdead_beec).is_err());
    }

    #[test]
    fn duplicar_para_aplica_so_o_acesso_pedido() {
        let secao = Secao::criar(4096).expect("criar");
        // Cópia só de leitura do arquivo de paginação: mapear para escrita tem de falhar.
        let valor = duplicar_para(processo_atual(), secao.handle().as_handle(), FILE_MAP_READ)
            .expect("duplicar");
        // SAFETY: valor recém-duplicado neste mesmo processo, de posse nossa.
        let leitura = unsafe { OwnedHandle::from_raw_handle(valor as usize as RawHandle) };
        assert!(Vista::mapear(&leitura, FILE_MAP_READ).is_ok());
        assert!(Vista::mapear(&leitura, FILE_MAP_WRITE).is_err());
    }

    #[test]
    fn mapeamento_de_escrita_cobre_a_secao_e_some_no_drop() {
        let secao = Secao::criar(100).expect("criar");
        {
            let mut m = secao.mapear_para_escrita().expect("mapear");
            assert_eq!(m.as_mut().len(), 100);
            m.as_mut()[99] = 7;
        }
        let copia = copiar_secao(secao.handle(), 100, 100).expect("copiar");
        assert_eq!(copia[99], 7);
    }

    #[test]
    fn encerrar_processo_derruba_o_filho() {
        let mut filho = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("iniciar ping");
        encerrar_processo(filho.as_handle()).expect("encerrar");
        let estado = filho.wait().expect("esperar");
        assert_eq!(estado.code(), Some(1));
    }
}
