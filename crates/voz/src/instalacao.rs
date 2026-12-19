//! Pacotes de idioma do lado da GUI: conferir, instalar e montar a pasta que o `cps-voz` lê.
//!
//! - **Conferir**: lê no máximo [`MAX_PACOTE`] bytes, calcula o SHA-384 do arquivo inteiro e só
//!   segue se ele estiver no [`Manifesto`]. Só então o formato é lido ([`pacote::ler`]).
//! - **Instalar**: copia um pacote conferido para a pasta de pacotes com o nome canônico.
//! - **Montar**: junta a base instalada com os pacotes válidos numa pasta do cache,
//!   `<cache>/<chave>/espeak-ng-data`, arquivos 0444. O `cps-voz` recebe essa pasta (o Landlock
//!   libera uma só). Sem pacote válido, a base é usada direto, sem cópia.
//!
//! O hash protege contra download errado, corrompido ou adulterado no caminho. Não protege
//! contra um programa que já roda como o usuário: esse já pode mais que o `cps-voz` confinado.

use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha384};

use crate::manifesto::{self, Manifesto};
use crate::pacote::{self, MAX_PACOTE};
use crate::protocolo::Idioma;

/// Pacotes na pasta, no máximo (os outros são ignorados).
const MAX_ARQUIVOS: usize = 64;
/// Pastas montadas sem uso há mais que isto saem do cache.
const VALIDADE_CACHE: Duration = Duration::from_secs(7 * 24 * 3600);
const EXTENSAO: &str = "cpsvoz";

/// Por que um pacote não foi aceito.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recusa {
    /// Maior que [`MAX_PACOTE`].
    Grande,
    /// Não deu para ler o arquivo.
    Ilegivel(String),
    /// O nome diz outra versão do motor (e o hash não bate com esta).
    OutraVersao { idioma: Idioma, versao: String },
    /// O hash não está no manifesto: corrompido, adulterado ou não é pacote nosso.
    NaoConfere,
    /// Hash certo, formato errado: só se o manifesto estiver errado.
    Formato(String),
}

impl fmt::Display for Recusa {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Recusa::Grande => write!(f, "arquivo grande demais"),
            Recusa::Ilegivel(e) => write!(f, "não foi possível ler: {e}"),
            Recusa::OutraVersao { versao, .. } => write!(f, "pacote da versão {versao}"),
            Recusa::NaoConfere => write!(f, "conteúdo não confere"),
            Recusa::Formato(e) => write!(f, "formato: {e}"),
        }
    }
}

/// Pacote que passou no hash e no formato.
#[derive(Debug)]
pub struct Conferido {
    pub idioma: Idioma,
    pub sha384: [u8; 48],
    pub bytes: Vec<u8>,
    pub pacote: pacote::Pacote,
}

pub fn sha384(bytes: &[u8]) -> [u8; 48] {
    Sha384::digest(bytes).into()
}

/// Lê no máximo [`MAX_PACOTE`] bytes; maior que isso é [`Recusa::Grande`] sem ler o resto.
pub fn ler_limitado(caminho: &Path) -> Result<Vec<u8>, Recusa> {
    let f = fs::File::open(caminho).map_err(|e| Recusa::Ilegivel(e.kind().to_string()))?;
    let meta = f
        .metadata()
        .map_err(|e| Recusa::Ilegivel(e.kind().to_string()))?;
    if !meta.is_file() {
        return Err(Recusa::Ilegivel("não é um arquivo".into()));
    }
    if meta.len() > MAX_PACOTE {
        return Err(Recusa::Grande);
    }
    let mut v = Vec::with_capacity(meta.len() as usize);
    f.take(MAX_PACOTE + 1)
        .read_to_end(&mut v)
        .map_err(|e| Recusa::Ilegivel(e.kind().to_string()))?;
    if v.len() as u64 > MAX_PACOTE {
        return Err(Recusa::Grande);
    }
    Ok(v)
}

/// Hash primeiro; formato só se o hash estiver no manifesto. `nome` (o do arquivo) serve só
/// para explicar a recusa: nunca decide a aceitação.
pub fn conferir(bytes: Vec<u8>, m: &Manifesto, nome: Option<&str>) -> Result<Conferido, Recusa> {
    let h = sha384(&bytes);
    let Some(idioma) = m.idioma_do_hash(&h) else {
        if let Some((idioma, versao)) = nome.and_then(manifesto::versao_no_nome)
            && versao != m.versao_texto()
        {
            return Err(Recusa::OutraVersao { idioma, versao });
        }
        return Err(Recusa::NaoConfere);
    };
    let p = pacote::ler(&bytes).map_err(|e| Recusa::Formato(e.to_string()))?;
    if p.idioma != idioma || p.versao != m.versao {
        return Err(Recusa::Formato("cabeçalho diferente do manifesto".into()));
    }
    Ok(Conferido {
        idioma,
        sha384: h,
        bytes,
        pacote: p,
    })
}

fn nome_do_arquivo(caminho: &Path) -> Option<&str> {
    caminho.file_name().and_then(|n| n.to_str())
}

/// Confere `origem` e copia para `pasta` com o nome canônico (troca atômica; um pacote mais
/// antigo do mesmo idioma é substituído).
pub fn instalar(origem: &Path, pasta: &Path, m: &Manifesto) -> Result<Idioma, Recusa> {
    let bytes = ler_limitado(origem)?;
    let c = conferir(bytes, m, nome_do_arquivo(origem))?;
    let erro = |e: io::Error| Recusa::Ilegivel(e.kind().to_string());
    fs::create_dir_all(pasta).map_err(erro)?;
    let destino = pasta.join(m.nome_arquivo(c.idioma));
    let temp = pasta.join(format!(
        ".{}.{}.tmp",
        m.nome_arquivo(c.idioma),
        std::process::id()
    ));
    let gravar = || -> io::Result<()> {
        let mut f = fs::File::create(&temp)?;
        f.write_all(&c.bytes)?;
        f.sync_all()?;
        fs::set_permissions(&temp, fs::Permissions::from_mode(0o644))?;
        fs::rename(&temp, &destino)
    };
    gravar().map_err(|e| {
        let _ = fs::remove_file(&temp);
        erro(e)
    })?;
    Ok(c.idioma)
}

/// O que há na pasta de pacotes.
#[derive(Debug, Default)]
pub struct Inventario {
    pub validos: Vec<Conferido>,
    /// Nome do arquivo e o motivo.
    pub recusados: Vec<(String, Recusa)>,
}

impl Inventario {
    pub fn idiomas(&self) -> Vec<Idioma> {
        self.validos.iter().map(|c| c.idioma).collect()
    }
}

/// Confere cada `*.cpsvoz` da pasta (pasta ausente = vazia). Dois pacotes do mesmo idioma: fica
/// o primeiro em ordem de nome.
pub fn inventario(pasta: &Path, m: &Manifesto) -> Inventario {
    let mut inv = Inventario::default();
    let Ok(ler) = fs::read_dir(pasta) else {
        return inv;
    };
    let mut nomes: Vec<PathBuf> = ler
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == EXTENSAO))
        .filter(|p| nome_do_arquivo(p).is_some_and(|n| !n.starts_with('.')))
        .collect();
    nomes.sort();
    nomes.truncate(MAX_ARQUIVOS);
    for caminho in nomes {
        let nome = nome_do_arquivo(&caminho).unwrap_or_default().to_string();
        match ler_limitado(&caminho).and_then(|b| conferir(b, m, Some(&nome))) {
            Ok(c) if inv.validos.iter().any(|v| v.idioma == c.idioma) => {}
            Ok(c) => inv.validos.push(c),
            Err(r) => inv.recusados.push((nome, r)),
        }
    }
    inv
}

/// Pasta pronta para o `cps-voz`.
#[derive(Debug)]
pub struct Montagem {
    pub pasta: PathBuf,
    pub inventario: Inventario,
}

/// Junta `base` (a `espeak-ng-data` instalada com o leitor) e os pacotes válidos de `pacotes`.
pub fn montar(base: &Path, pacotes: &Path, cache: &Path, m: &Manifesto) -> io::Result<Montagem> {
    let base = fs::canonicalize(base)?;
    let mut inventario = inventario(pacotes, m);
    // Pacote de idioma que a base já traz (instalação de desenvolvimento) não muda nada.
    inventario
        .validos
        .retain(|c| !base.join(c.idioma.dicionario()).exists());
    if inventario.validos.is_empty() {
        return Ok(Montagem {
            pasta: base,
            inventario,
        });
    }
    let arquivos = listar(&base)?;
    let chave = chave(&base, &arquivos, &inventario)?;
    fs::create_dir_all(cache)?;
    let final_ = cache.join(&chave);
    let dados = final_.join("espeak-ng-data");
    if !dados.join("phontab").is_file() {
        let temp = cache.join(format!(".{chave}.{}.tmp", std::process::id()));
        let _ = fs::remove_dir_all(&temp);
        let r = copiar(&base, &arquivos, &inventario, &temp.join("espeak-ng-data"))
            .and_then(|()| fs::rename(&temp, &final_));
        if let Err(e) = r {
            let _ = fs::remove_dir_all(&temp);
            // outra instância montou a mesma chave ao mesmo tempo
            if !dados.join("phontab").is_file() {
                return Err(e);
            }
        }
    }
    if let Ok(f) = fs::File::open(&final_) {
        let _ = f.set_modified(SystemTime::now());
    }
    limpar_cache(cache, &chave);
    Ok(Montagem {
        pasta: fs::canonicalize(dados)?,
        inventario,
    })
}

/// Arquivos da base (caminho relativo, tamanho, mtime), em ordem. Segue links; até 4 níveis.
fn listar(base: &Path) -> io::Result<Vec<(PathBuf, u64, SystemTime)>> {
    fn andar(
        raiz: &Path,
        rel: &Path,
        nivel: u8,
        v: &mut Vec<(PathBuf, u64, SystemTime)>,
    ) -> io::Result<()> {
        let mut entradas: Vec<_> = fs::read_dir(raiz.join(rel))?
            .filter_map(Result::ok)
            .map(|e| e.file_name())
            .collect();
        entradas.sort();
        for nome in entradas {
            let r = rel.join(&nome);
            let meta = fs::metadata(raiz.join(&r))?;
            if meta.is_dir() && nivel < 4 {
                andar(raiz, &r, nivel + 1, v)?;
            } else if meta.is_file() {
                v.push((r, meta.len(), meta.modified()?));
            }
        }
        Ok(())
    }
    let mut v = Vec::new();
    andar(base, Path::new(""), 0, &mut v)?;
    Ok(v)
}

fn chave(
    base: &Path,
    arquivos: &[(PathBuf, u64, SystemTime)],
    inv: &Inventario,
) -> io::Result<String> {
    let mut h = Sha384::new();
    h.update(b"cps-voz montagem 1\0");
    h.update(base.as_os_str().as_encoded_bytes());
    for (r, tam, mtime) in arquivos {
        let ns = mtime
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        h.update(b"\0");
        h.update(r.as_os_str().as_encoded_bytes());
        h.update(tam.to_le_bytes());
        h.update(ns.to_le_bytes());
    }
    let mut hashes: Vec<[u8; 48]> = inv.validos.iter().map(|c| c.sha384).collect();
    hashes.sort();
    for x in hashes {
        h.update(x);
    }
    let d: [u8; 48] = h.finalize().into();
    Ok(manifesto::hex(&d[..16]))
}

fn copiar(
    base: &Path,
    arquivos: &[(PathBuf, u64, SystemTime)],
    inv: &Inventario,
    destino: &Path,
) -> io::Result<()> {
    fs::create_dir_all(destino)?;
    for (r, _, _) in arquivos {
        let d = destino.join(r);
        if let Some(p) = d.parent() {
            fs::create_dir_all(p)?;
        }
        fs::copy(base.join(r), &d)?;
        fs::set_permissions(&d, fs::Permissions::from_mode(0o444))?;
    }
    for c in &inv.validos {
        for (nome, faixa) in &c.pacote.entradas {
            let d = destino.join(nome);
            if let Some(p) = d.parent() {
                fs::create_dir_all(p)?;
            }
            // create_new: um pacote nunca troca um arquivo da base nem de outro pacote
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&d)?;
            f.write_all(&c.bytes[faixa.clone()])?;
            fs::set_permissions(&d, fs::Permissions::from_mode(0o444))?;
        }
    }
    Ok(())
}

/// Tira do cache montagens antigas (sem uso há [`VALIDADE_CACHE`]) e temporárias esquecidas.
/// Só toca nomes que esta função cria: 32 dígitos hex ou `.<hex>.<pid>.tmp`.
fn limpar_cache(cache: &Path, atual: &str) {
    let Ok(ler) = fs::read_dir(cache) else {
        return;
    };
    let agora = SystemTime::now();
    for e in ler.filter_map(Result::ok) {
        let nome = e.file_name();
        let Some(nome) = nome.to_str() else { continue };
        let hex32 = |s: &str| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit());
        let nosso = hex32(nome)
            || (nome.starts_with('.')
                && nome.ends_with(".tmp")
                && nome[1..].split('.').next().is_some_and(hex32));
        if !nosso || nome == atual {
            continue;
        }
        let velho = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| agora.duration_since(t).ok())
            .is_some_and(|d| {
                d > if nome.starts_with('.') {
                    Duration::from_secs(3600)
                } else {
                    VALIDADE_CACHE
                }
            });
        if velho {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    struct Pasta(PathBuf);
    impl Pasta {
        fn nova(nome: &str) -> Pasta {
            let p = std::env::temp_dir().join(format!("voz-inst-{nome}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Pasta(p)
        }
    }
    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn pacote_ru() -> Vec<u8> {
        pacote::escrever([1, 52, 0], Idioma::Ru, &[("ru_dict", b"dicionario russo")]).unwrap()
    }

    fn manifesto_de(pacotes: &[(Idioma, &[u8])]) -> Manifesto {
        let v: Vec<(Idioma, &'static str)> = pacotes
            .iter()
            .map(|(i, b)| (*i, &*Box::leak(manifesto::hex(&sha384(b)).into_boxed_str())))
            .collect();
        Manifesto {
            versao: [1, 52, 0],
            pacotes: Box::leak(v.into_boxed_slice()),
        }
    }

    fn base(p: &Path) -> PathBuf {
        let b = p.join("base");
        fs::create_dir_all(b.join("lang/zle")).unwrap();
        for n in pacote::NUCLEO {
            fs::write(b.join(n), n).unwrap();
        }
        fs::write(b.join("pt_dict"), "pt").unwrap();
        fs::write(b.join("lang/zle/ru"), "name russian").unwrap();
        b
    }

    #[test]
    fn um_byte_trocado_e_recusado() {
        let bom = pacote_ru();
        let m = manifesto_de(&[(Idioma::Ru, &bom)]);
        assert_eq!(conferir(bom.clone(), &m, None).unwrap().idioma, Idioma::Ru);
        for i in [0, 12, bom.len() / 2, bom.len() - 1] {
            let mut ruim = bom.clone();
            ruim[i] ^= 1;
            assert_eq!(
                conferir(ruim, &m, None).unwrap_err(),
                Recusa::NaoConfere,
                "byte {i}"
            );
        }
    }

    #[test]
    fn outra_versao_pelo_nome() {
        let m = manifesto_de(&[(Idioma::Ru, &pacote_ru())]);
        let velho = pacote::escrever([1, 51, 0], Idioma::Ru, &[("ru_dict", b"x")]).unwrap();
        assert_eq!(
            conferir(velho.clone(), &m, Some("cps-voz-ru-1.51.0.cpsvoz")).unwrap_err(),
            Recusa::OutraVersao {
                idioma: Idioma::Ru,
                versao: "1.51.0".into()
            }
        );
        // mesmo nome de versão, conteúdo diferente: não confere
        assert_eq!(
            conferir(velho, &m, Some("cps-voz-ru-1.52.0.cpsvoz")).unwrap_err(),
            Recusa::NaoConfere
        );
    }

    #[test]
    fn hash_certo_com_cabecalho_errado_e_recusado() {
        // manifesto que aceitaria um pacote ru marcado como ko: o cabeçalho tem de bater
        let b = pacote::escrever([1, 52, 0], Idioma::Ko, &[("ru_dict", b"x")]).unwrap();
        let m = manifesto_de(&[(Idioma::Ru, &b)]);
        assert!(matches!(conferir(b, &m, None), Err(Recusa::Formato(_))));
    }

    #[test]
    fn instalar_usa_o_nome_canonico_e_recusa_grande() {
        let p = Pasta::nova("instalar");
        let bom = pacote_ru();
        let m = manifesto_de(&[(Idioma::Ru, &bom)]);
        let origem = p.0.join("baixado (1).bin");
        fs::write(&origem, &bom).unwrap();
        let destino = p.0.join("vozes");
        assert_eq!(instalar(&origem, &destino, &m), Ok(Idioma::Ru));
        assert_eq!(
            fs::read(destino.join("cps-voz-ru-1.52.0.cpsvoz")).unwrap(),
            bom
        );
        let nomes: Vec<_> = fs::read_dir(&destino).unwrap().collect();
        assert_eq!(nomes.len(), 1, "sem temporário sobrando");

        let grande = p.0.join("grande.cpsvoz");
        fs::File::create(&grande)
            .unwrap()
            .set_len(MAX_PACOTE + 1)
            .unwrap();
        assert_eq!(instalar(&grande, &destino, &m), Err(Recusa::Grande));
        assert!(matches!(
            instalar(&p.0.join("nao-existe"), &destino, &m),
            Err(Recusa::Ilegivel(_))
        ));
    }

    #[test]
    fn montar_junta_base_e_pacote_e_reaproveita() {
        let p = Pasta::nova("montar");
        let base = base(&p.0);
        let bom = pacote_ru();
        let m = manifesto_de(&[(Idioma::Ru, &bom)]);
        let vozes = p.0.join("vozes");
        let cache = p.0.join("cache");

        // sem pacote: a própria base, sem cópia
        let sem = montar(&base, &vozes, &cache, &m).unwrap();
        assert_eq!(sem.pasta, fs::canonicalize(&base).unwrap());
        assert!(!cache.exists());

        fs::create_dir_all(&vozes).unwrap();
        fs::write(vozes.join("cps-voz-ru-1.52.0.cpsvoz"), &bom).unwrap();
        let mut adulterado = bom.clone();
        adulterado[20] ^= 0xff;
        fs::write(vozes.join("copia-ru.cpsvoz"), &adulterado).unwrap();
        fs::write(vozes.join("cps-voz-ko-1.51.0.cpsvoz"), b"velho").unwrap();
        fs::write(vozes.join("leia-me.txt"), b"ignorado").unwrap();

        let mt = montar(&base, &vozes, &cache, &m).unwrap();
        assert_eq!(mt.inventario.idiomas(), vec![Idioma::Ru]);
        let mut recusas = mt.inventario.recusados.clone();
        recusas.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            recusas,
            vec![
                ("copia-ru.cpsvoz".to_string(), Recusa::NaoConfere),
                (
                    "cps-voz-ko-1.51.0.cpsvoz".to_string(),
                    Recusa::OutraVersao {
                        idioma: Idioma::Ko,
                        versao: "1.51.0".into()
                    }
                ),
            ]
        );
        assert!(mt.pasta.starts_with(fs::canonicalize(&cache).unwrap()));
        assert_eq!(
            fs::read(mt.pasta.join("ru_dict")).unwrap(),
            b"dicionario russo"
        );
        assert_eq!(
            fs::read(mt.pasta.join("lang/zle/ru")).unwrap(),
            b"name russian"
        );
        assert_eq!(fs::read(mt.pasta.join("phontab")).unwrap(), b"phontab");
        let modo = fs::metadata(mt.pasta.join("ru_dict"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(modo & 0o777, 0o444);

        // de novo: mesma pasta, nada recopiado
        let marca = fs::metadata(mt.pasta.join("phontab"))
            .unwrap()
            .modified()
            .unwrap();
        let de_novo = montar(&base, &vozes, &cache, &m).unwrap();
        assert_eq!(de_novo.pasta, mt.pasta);
        assert_eq!(
            fs::metadata(de_novo.pasta.join("phontab"))
                .unwrap()
                .modified()
                .unwrap(),
            marca
        );
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);
    }

    #[test]
    fn pacote_nao_sobrescreve_a_base() {
        let p = Pasta::nova("sobrescreve");
        let base = base(&p.0);
        // pacote "ru" que traz também um phontab: manifesto o aceitaria, a montagem não
        let b = pacote::escrever(
            [1, 52, 0],
            Idioma::Ru,
            &[("ru_dict", b"x"), ("phontab", b"trocado")],
        )
        .unwrap();
        let m = manifesto_de(&[(Idioma::Ru, &b)]);
        let vozes = p.0.join("vozes");
        fs::create_dir_all(&vozes).unwrap();
        fs::write(vozes.join("ru.cpsvoz"), &b).unwrap();
        let cache = p.0.join("cache");
        assert!(montar(&base, &vozes, &cache, &m).is_err());
        // nada pela metade no cache
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
    }

    #[test]
    fn idioma_que_a_base_ja_tem_nao_monta() {
        let p = Pasta::nova("ja-tem");
        let base = base(&p.0);
        fs::write(base.join("ru_dict"), "da base").unwrap();
        let bom = pacote_ru();
        let m = manifesto_de(&[(Idioma::Ru, &bom)]);
        let vozes = p.0.join("vozes");
        fs::create_dir_all(&vozes).unwrap();
        fs::write(vozes.join("cps-voz-ru-1.52.0.cpsvoz"), &bom).unwrap();
        let mt = montar(&base, &vozes, &p.0.join("cache"), &m).unwrap();
        assert_eq!(mt.pasta, fs::canonicalize(&base).unwrap());
    }

    #[test]
    fn limpeza_so_toca_nomes_proprios_e_velhos() {
        let p = Pasta::nova("limpar");
        let velho = SystemTime::now() - Duration::from_secs(8 * 24 * 3600);
        let mk = |n: &str| {
            let d = p.0.join(n);
            fs::create_dir_all(&d).unwrap();
            fs::File::open(&d).unwrap().set_modified(velho).unwrap();
        };
        let atual = "0123456789abcdef0123456789abcdef";
        mk(atual);
        mk("fedcba9876543210fedcba9876543210");
        mk(".fedcba9876543210fedcba9876543210.77.tmp");
        mk("minha-pasta");
        limpar_cache(&p.0, atual);
        let mut sobra: Vec<String> = fs::read_dir(&p.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        sobra.sort();
        assert_eq!(sobra, vec![atual.to_string(), "minha-pasta".to_string()]);
    }
}
