//! Transporte Windows (etapa 2 do port, `docs/opencode/windows-plano.md`).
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
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_BASIC_INFORMATION,
    MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_READWRITE, UnmapViewOfFile, VirtualQuery,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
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
        let mut quadro = Vec::with_capacity(CABECALHO_QUADRO + dados.len());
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
    let real = vista.tamanho()?;
    if declarado > real {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("seção declarada com {declarado} bytes, mas a vista tem {real}"),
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

    /// Tamanho real da região mapeada (múltiplo da página; ≥ o tamanho da seção).
    fn tamanho(&self) -> io::Result<usize> {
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
        Ok(unsafe { info.assume_init() }.RegionSize)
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
