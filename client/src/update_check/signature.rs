//! Verificacion de la firma minisign de un paquete (change `actualizacion-automatica`, lote 2).
//!
//! La autenticidad la da la FIRMA, no el transporte ni el host (D2/D3 del diseno). El `.sig` que
//! trae el manifiesto es el base64 del texto minisign completo (formato de cargo-packager) y el
//! comentario de confianza, que tambien va firmado, declara `version:X.Y.Z` entre campos separados
//! por TABULADOR. Esa version se lee SOLO despues de que la firma haya verificado: antes de eso es
//! texto que cualquiera pudo escribir.
//!
//! Puro: sin disco ni red. Solo escritorio (como todo `update_check`).

use minisign_verify::{PublicKey, Signature};

use super::version::Version;

/// Por que un paquete no se acepta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SigError {
    /// La `signature` no es base64 de un texto minisign legible (vacia, truncada, otra cosa).
    Malformed,
    /// La firma esta bien formada pero no verifica: contenido o comentario alterados.
    Invalid,
    /// La firma es de una clave que no esta en la lista (clave ajena).
    UnknownKey,
    /// No hay claves con las que verificar: nada se acepta (cerrado por defecto).
    NoKeys,
    /// Firma heredada, sin prehash (`minisign -l`): la app no la admite.
    Legacy,
    /// La firma es buena pero su comentario no declara ningun campo `version`.
    MissingVersion,
    /// La firma es buena pero su comentario declara `version` mas de una vez: ambiguo.
    DuplicateVersion,
    /// La firma es buena pero declara otra version que la del manifiesto.
    VersionMismatch,
}

/// Con que clave verifico el paquete: su posicion en la lista dada (la principal va primero).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyUsed(pub usize);

/// Verifica `bytes` contra `sig_b64` con CUALQUIERA de `keys` (se prueban en orden) y exige que la
/// version firmada sea la del manifiesto.
pub fn verify_package(
    bytes: &[u8],
    sig_b64: &str,
    keys: &[PublicKey],
    manifest_version: Version,
) -> Result<KeyUsed, SigError> {
    use base64::Engine as _;
    let raw = base64::engine::general_purpose::STANDARD
        .decode(sig_b64.trim())
        .map_err(|_| SigError::Malformed)?;
    let text = String::from_utf8(raw).map_err(|_| SigError::Malformed)?;
    let signature = Signature::decode(&text).map_err(|_| SigError::Malformed)?;
    if keys.is_empty() {
        return Err(SigError::NoKeys);
    }
    // `allow_legacy = false`: solo firmas con prehash (la CLI actual las escribe asi). Se prueba
    // cada clave en orden; si ninguna acepta, el error mas INFORMATIVO gana: una clave que
    // reconocio la firma y la vio mal (`Invalid`) pesa mas que una firma heredada, y esta mas que
    // «ninguna clave es la que firmo» (`UnknownKey`).
    let mut error = SigError::UnknownKey;
    for (i, key) in keys.iter().enumerate() {
        match key.verify(bytes, &signature, false) {
            Ok(()) => {
                // Hasta aqui el comentario era texto de cualquiera; ahora esta firmado.
                check_signed_version(signature.trusted_comment(), manifest_version)?;
                return Ok(KeyUsed(i));
            }
            Err(minisign_verify::Error::UnexpectedKeyId) => {}
            Err(minisign_verify::Error::UnexpectedAlgorithm) => {
                if error == SigError::UnknownKey {
                    error = SigError::Legacy;
                }
            }
            Err(_) => error = SigError::Invalid,
        }
    }
    Err(error)
}

/// La prueba de que un paquete verifico: la version firmada y la firma. NO lleva los bytes (el
/// paquete puede pesar 128 MiB): sirve para RE-verificar el archivo que despues se lee del disco
/// (el `.part` del AppImage, el instalador NSIS justo antes de lanzarlo). Campos privados: solo
/// una verificacion con exito la construye.
#[derive(Debug, Clone)]
pub struct Proof {
    version: Version,
    signature: String,
}

impl Proof {
    /// La version que firmo la clave (ya igual a la del manifiesto).
    pub fn version(&self) -> Version {
        self.version
    }

    /// Vuelve a verificar `bytes` (releidos del disco) contra la firma y la version de esta prueba.
    pub fn recheck(&self, bytes: &[u8], keys: &[PublicKey]) -> Result<(), SigError> {
        verify_package(bytes, &self.signature, keys, self.version).map(|_| ())
    }
}

/// Un paquete cuyos bytes VERIFICARON: el unico tipo que `stage` acepta escribir como instalable.
/// Campos privados y sin constructor publico: la unica forma de tener uno es [`verify_into_package`].
pub struct VerifiedPackage {
    bytes: Vec<u8>,
    proof: Proof,
    key: KeyUsed,
}

impl VerifiedPackage {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn version(&self) -> Version {
        self.proof.version
    }
    pub fn key_used(&self) -> KeyUsed {
        self.key
    }
    pub fn proof(&self) -> &Proof {
        &self.proof
    }
}

impl std::fmt::Debug for VerifiedPackage {
    // Sin volcar los bytes: pueden ser decenas de MiB.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifiedPackage")
            .field("version", &self.proof.version)
            .field("bytes", &self.bytes.len())
            .field("key", &self.key)
            .finish()
    }
}

/// Como [`verify_package`], pero entrega el paquete verificado (los bytes ya son suyos).
pub fn verify_into_package(
    bytes: Vec<u8>,
    sig_b64: &str,
    keys: &[PublicKey],
    manifest_version: Version,
) -> Result<VerifiedPackage, SigError> {
    let key = verify_package(&bytes, sig_b64, keys, manifest_version)?;
    // La version de la prueba es la del manifiesto, que `verify_package` acaba de exigir IGUAL a la
    // firmada: el nombre de archivo que salga de ella es el de la version verificada.
    let proof = Proof { version: manifest_version, signature: sig_b64.to_string() };
    Ok(VerifiedPackage { bytes, proof, key })
}

/// El comentario de confianza ya VERIFICADO declara exactamente la version del manifiesto.
///
/// Los campos van separados por TABULADOR y el campo es `version:<texto>`. Se compara el TEXTO
/// canonico `X.Y.Z` (no el numero): `0.2.00` o `v0.2.0` no valen por «leerse igual», y
/// `xversion:0.2.0` no es el campo. Un campo repetido es ambiguo y se rechaza aunque coincida.
fn check_signed_version(trusted_comment: &str, manifest: Version) -> Result<(), SigError> {
    let mut declared = trusted_comment.split('\t').filter_map(|f| f.strip_prefix("version:"));
    let Some(signed) = declared.next() else {
        return Err(SigError::MissingVersion);
    };
    if declared.next().is_some() {
        return Err(SigError::DuplicateVersion);
    }
    let expected = format!("{}.{}.{}", manifest.major, manifest.minor, manifest.patch);
    if manifest.pre || signed != expected {
        return Err(SigError::VersionMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARGA: &[u8] = include_bytes!("testdata/carga.bin");

    fn clave(texto: &str) -> PublicKey {
        PublicKey::decode(texto).expect("clave de prueba")
    }
    fn principal() -> PublicKey {
        clave(include_str!("testdata/prueba-principal.pub"))
    }
    fn reserva() -> PublicKey {
        clave(include_str!("testdata/prueba-reserva.pub"))
    }
    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    const SIG_PRINCIPAL_020: &str = include_str!("testdata/prueba-principal-v0.2.0.sig");
    const SIG_RESERVA_020: &str = include_str!("testdata/prueba-reserva-v0.2.0.sig");
    const SIG_AJENA_020: &str = include_str!("testdata/prueba-ajena-v0.2.0.sig");
    const SIG_HEREDADA: &str = include_str!("testdata/prueba-principal-heredada.sig");

    fn base64_de(texto: &[u8]) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(texto)
    }
    /// El texto minisign que lleva dentro un `.sig` (su base64 decodificado).
    fn texto_de(sig: &str) -> Vec<u8> {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.decode(sig.trim()).unwrap()
    }

    #[test]
    fn una_firma_valida_con_la_principal_se_acepta() {
        let keys = [principal(), reserva()];
        assert_eq!(verify_package(CARGA, SIG_PRINCIPAL_020, &keys, v("0.2.0")), Ok(KeyUsed(0)));
    }

    #[test]
    fn una_firma_valida_con_la_reserva_se_acepta_y_se_dice_cual() {
        let keys = [principal(), reserva()];
        assert_eq!(verify_package(CARGA, SIG_RESERVA_020, &keys, v("0.2.0")), Ok(KeyUsed(1)));
    }

    #[test]
    fn un_byte_alterado_del_paquete_se_rechaza() {
        let keys = [principal(), reserva()];
        let mut alterado = CARGA.to_vec();
        alterado[10] ^= 0x01;
        assert_ne!(alterado, CARGA);
        assert_eq!(
            verify_package(&alterado, SIG_PRINCIPAL_020, &keys, v("0.2.0")),
            Err(SigError::Invalid)
        );
        // Tambien recortado o ampliado.
        assert_eq!(
            verify_package(&CARGA[1..], SIG_PRINCIPAL_020, &keys, v("0.2.0")),
            Err(SigError::Invalid)
        );
        assert_eq!(
            verify_package(&[CARGA, &[0]].concat(), SIG_PRINCIPAL_020, &keys, v("0.2.0")),
            Err(SigError::Invalid)
        );
    }

    #[test]
    fn una_clave_ajena_se_rechaza_como_clave_desconocida() {
        let keys = [principal(), reserva()];
        assert_eq!(
            verify_package(CARGA, SIG_AJENA_020, &keys, v("0.2.0")),
            Err(SigError::UnknownKey)
        );
        // Y una firma buena de la principal no vale si la principal no esta en la lista.
        assert_eq!(
            verify_package(CARGA, SIG_PRINCIPAL_020, &[reserva()], v("0.2.0")),
            Err(SigError::UnknownKey)
        );
    }

    #[test]
    fn sin_claves_no_se_acepta_nada() {
        assert_eq!(
            verify_package(CARGA, SIG_PRINCIPAL_020, &[], v("0.2.0")),
            Err(SigError::NoKeys)
        );
    }

    #[test]
    fn el_comentario_de_confianza_alterado_se_rechaza() {
        // El comentario va firmado: cambiar `version:0.2.0` por `version:9.9.9` (misma longitud)
        // invalida la firma global aunque el paquete y su firma de datos sigan intactos.
        let keys = [principal(), reserva()];
        let texto = String::from_utf8(texto_de(SIG_PRINCIPAL_020)).unwrap();
        assert!(texto.contains("version:0.2.0"));
        let alterado = base64_de(texto.replace("version:0.2.0", "version:9.9.9").as_bytes());
        assert_eq!(verify_package(CARGA, &alterado, &keys, v("9.9.9")), Err(SigError::Invalid));
    }

    #[test]
    fn la_firma_heredada_sin_prehash_no_se_admite() {
        let keys = [principal(), reserva()];
        assert_eq!(verify_package(CARGA, SIG_HEREDADA, &keys, v("0.2.0")), Err(SigError::Legacy));
    }

    const SIG_V030: &str = include_str!("testdata/prueba-principal-v0.3.0.sig");
    const SIG_SIN_VERSION: &str = include_str!("testdata/prueba-principal-sin-version.sig");
    const SIG_DUPLICADA: &str = include_str!("testdata/prueba-principal-version-duplicada.sig");
    const SIG_PREFIJO_X: &str = include_str!("testdata/prueba-principal-prefijo-x.sig");
    const SIG_CERO_EXTRA: &str = include_str!("testdata/prueba-principal-cero-extra.sig");
    const SIG_PRERELEASE: &str = include_str!("testdata/prueba-principal-prerelease.sig");

    #[test]
    fn la_version_firmada_distinta_de_la_del_manifiesto_se_rechaza() {
        let keys = [principal(), reserva()];
        // Firmado 0.3.0, manifiesto 0.2.0 y al reves: un paquete viejo bajo una version nueva.
        assert_eq!(
            verify_package(CARGA, SIG_V030, &keys, v("0.2.0")),
            Err(SigError::VersionMismatch)
        );
        assert_eq!(
            verify_package(CARGA, SIG_PRINCIPAL_020, &keys, v("0.3.0")),
            Err(SigError::VersionMismatch)
        );
        assert_eq!(verify_package(CARGA, SIG_V030, &keys, v("0.3.0")), Ok(KeyUsed(0)));
    }

    #[test]
    fn un_comentario_sin_version_se_rechaza() {
        let keys = [principal(), reserva()];
        assert_eq!(
            verify_package(CARGA, SIG_SIN_VERSION, &keys, v("0.2.0")),
            Err(SigError::MissingVersion)
        );
    }

    #[test]
    fn la_version_es_un_campo_exacto_no_una_subcadena() {
        let keys = [principal(), reserva()];
        // `xversion:0.2.0` no es el campo `version`.
        assert_eq!(
            verify_package(CARGA, SIG_PREFIJO_X, &keys, v("0.2.0")),
            Err(SigError::MissingVersion)
        );
        // `0.2.00` no es `0.2.0` aunque se lea como el mismo numero.
        assert_eq!(
            verify_package(CARGA, SIG_CERO_EXTRA, &keys, v("0.2.0")),
            Err(SigError::VersionMismatch)
        );
        // Un prelanzamiento firmado no vale para el manifiesto estable.
        assert_eq!(
            verify_package(CARGA, SIG_PRERELEASE, &keys, v("0.2.0")),
            Err(SigError::VersionMismatch)
        );
    }

    #[test]
    fn un_campo_version_repetido_se_rechaza_aunque_coincida() {
        let keys = [principal(), reserva()];
        assert_eq!(
            verify_package(CARGA, SIG_DUPLICADA, &keys, v("0.2.0")),
            Err(SigError::DuplicateVersion)
        );
    }

    #[test]
    fn la_version_solo_se_lee_tras_verificar_la_firma() {
        // Comentario alterado: si se leyera la version antes de verificar, la respuesta seria
        // `VersionMismatch`. Con la firma rota la respuesta es `Invalid`, siempre.
        let keys = [principal(), reserva()];
        let texto = String::from_utf8(texto_de(SIG_PRINCIPAL_020)).unwrap();
        let alterado = base64_de(texto.replace("version:0.2.0", "version:9.9.9").as_bytes());
        assert_eq!(verify_package(CARGA, &alterado, &keys, v("0.2.0")), Err(SigError::Invalid));
        // Y con el paquete alterado, igual.
        let mut malo = CARGA.to_vec();
        malo[0] ^= 0xff;
        assert_eq!(verify_package(&malo, SIG_V030, &keys, v("0.2.0")), Err(SigError::Invalid));
    }

    #[test]
    fn una_firma_malformada_se_rechaza_sin_panico() {
        let keys = [principal(), reserva()];
        let minisig_crudo = String::from_utf8(texto_de(SIG_PRINCIPAL_020)).unwrap();
        let casos: [(&str, String); 8] = [
            ("vacia", String::new()),
            (
                "solo espacios",
                "  
 "
                .to_string(),
            ),
            ("no es base64", "esto no es base64!!".to_string()),
            ("base64 de otra cosa", base64_de(b"hola, esto no es minisign")),
            ("base64 de nada", base64_de(b"")),
            // El texto minisign SIN envolver en base64 (lo que escribe `-x`): no es el formato.
            ("minisign sin base64", minisig_crudo.clone()),
            ("bytes no UTF-8", base64_de(&[0xff, 0xfe, 0x00, 0x80])),
            (
                "cuatro lineas vacias",
                base64_de(
                    b"



",
                ),
            ),
        ];
        for (nombre, sig) in &casos {
            assert_eq!(
                verify_package(CARGA, sig, &keys, v("0.2.0")),
                Err(SigError::Malformed),
                "{nombre}"
            );
        }
    }

    #[test]
    fn una_firma_truncada_en_cualquier_punto_se_rechaza_sin_panico() {
        let keys = [principal(), reserva()];
        let completa = SIG_PRINCIPAL_020.trim();
        assert!(completa.is_ascii());
        // Un recorte de menos de 4 caracteres solo quita el salto de linea final del texto
        // minisign: eso aun verifica. Todo recorte mayor rompe la ultima linea.
        for n in 0..completa.len() - 4 {
            assert_eq!(
                verify_package(CARGA, &completa[..n], &keys, v("0.2.0")),
                Err(SigError::Malformed),
                "recortada a {n} caracteres"
            );
        }
    }

    #[test]
    fn verificar_con_exito_entrega_el_paquete_con_sus_bytes_y_su_version() {
        let keys = [principal(), reserva()];
        let pkg = verify_into_package(CARGA.to_vec(), SIG_RESERVA_020, &keys, v("0.2.0")).unwrap();
        assert_eq!(pkg.bytes(), CARGA);
        assert_eq!(pkg.version(), v("0.2.0"));
        assert_eq!(pkg.proof().version(), v("0.2.0"));
        assert_eq!(pkg.key_used(), KeyUsed(1));
        // El Debug no vuelca los bytes.
        assert!(format!("{pkg:?}").contains(&format!("bytes: {}", CARGA.len())));
    }

    #[test]
    fn un_paquete_que_no_verifica_no_se_entrega() {
        let keys = [principal(), reserva()];
        let mut alterado = CARGA.to_vec();
        alterado[3] ^= 0x40;
        assert_eq!(
            verify_into_package(alterado, SIG_PRINCIPAL_020, &keys, v("0.2.0")).unwrap_err(),
            SigError::Invalid
        );
        assert_eq!(
            verify_into_package(CARGA.to_vec(), SIG_V030, &keys, v("0.2.0")).unwrap_err(),
            SigError::VersionMismatch
        );
        assert_eq!(
            verify_into_package(CARGA.to_vec(), SIG_AJENA_020, &keys, v("0.2.0")).unwrap_err(),
            SigError::UnknownKey
        );
    }

    #[test]
    fn la_prueba_reverifica_lo_leido_del_disco() {
        let keys = [principal(), reserva()];
        let pkg =
            verify_into_package(CARGA.to_vec(), SIG_PRINCIPAL_020, &keys, v("0.2.0")).unwrap();
        let proof = pkg.proof().clone();
        assert_eq!(proof.recheck(CARGA, &keys), Ok(()));
        // Un byte distinto, recortado o sin claves: no.
        let mut alterado = CARGA.to_vec();
        alterado[0] ^= 1;
        assert_eq!(proof.recheck(&alterado, &keys), Err(SigError::Invalid));
        assert_eq!(proof.recheck(&CARGA[1..], &keys), Err(SigError::Invalid));
        assert_eq!(proof.recheck(CARGA, &[]), Err(SigError::NoKeys));
        assert_eq!(proof.recheck(CARGA, &[reserva()]), Err(SigError::UnknownKey));
    }
}
