//! Rutas virtuales del almacén: la SEGUNDA barrera contra el path traversal.
//!
//! La primera es `ProjectId::parse` (un id jamás llega a una ruta sin validarse).
//! Esta es la segunda: aunque algún día se colara un nombre raro —un archivo
//! que el usuario metió a mano en la carpeta, un nombre devuelto por
//! `list_dir`—, una ruta SOLO se construye con segmentos validados, así que no
//! puede salirse de la raíz del almacén ni apuntar a otra unidad.

/// Por qué se rechazó un segmento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathError {
    Empty,
    /// `.` o `..`: la forma de salirse de la carpeta.
    Relative,
    /// Contiene `/` o `\`.
    Separator,
    Nul,
    /// Contiene `:` (letra de unidad, flujos alternativos de NTFS).
    Colon,
}

impl std::fmt::Display for PathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let causa = match self {
            PathError::Empty => "está vacío",
            PathError::Relative => "es una ruta relativa (`.` o `..`)",
            PathError::Separator => "contiene un separador de ruta",
            PathError::Nul => "contiene un carácter nulo",
            PathError::Colon => "contiene `:`",
        };
        write!(f, "nombre de archivo no válido: {causa}")
    }
}

impl std::error::Error for PathError {}

impl From<PathError> for crate::error::StoreError {
    fn from(e: PathError) -> Self {
        crate::error::StoreError::Io(e.to_string())
    }
}

/// Un componente de ruta ya validado.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Segment(String);

impl Segment {
    pub fn new(text: &str) -> Result<Self, PathError> {
        if text.is_empty() {
            return Err(PathError::Empty);
        }
        if text == "." || text == ".." {
            return Err(PathError::Relative);
        }
        if text.contains(['/', '\\']) {
            return Err(PathError::Separator);
        }
        if text.contains('\0') {
            return Err(PathError::Nul);
        }
        if text.contains(':') {
            return Err(PathError::Colon);
        }
        Ok(Segment(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Ruta RELATIVA a la raíz del almacén, hecha de segmentos validados.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct VPath(Vec<Segment>);

impl VPath {
    /// La raíz del almacén (ruta vacía).
    pub fn root() -> Self {
        VPath(Vec::new())
    }

    pub fn from_segments(parts: &[&str]) -> Result<Self, PathError> {
        parts.iter().map(|p| Segment::new(p)).collect::<Result<Vec<_>, _>>().map(VPath)
    }

    pub fn join(&self, segment: &str) -> Result<VPath, PathError> {
        let mut v = self.0.clone();
        v.push(Segment::new(segment)?);
        Ok(VPath(v))
    }

    pub fn parent(&self) -> Option<VPath> {
        if self.0.is_empty() {
            None
        } else {
            Some(VPath(self.0[..self.0.len() - 1].to_vec()))
        }
    }

    pub fn file_name(&self) -> Option<&str> {
        self.0.last().map(Segment::as_str)
    }

    pub fn segments(&self) -> &[Segment] {
        &self.0
    }

    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    /// Clave textual con `/` (la raíz es la cadena vacía): para `MemVfs` y logs.
    pub fn to_key(&self) -> String {
        self.0.iter().map(Segment::as_str).collect::<Vec<_>>().join("/")
    }
}

impl std::fmt::Display for VPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "/{}", self.to_key())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acepta_nombres_normales() {
        for ok in ["project.origami", "meta.json", "thumb.png", "Sin título 1", "a b", "x.tmp", "ñ"]
        {
            assert!(Segment::new(ok).is_ok(), "`{ok}`");
        }
        let id = "6ba7b810-9dad-41d1-80b4-00c04fd430c8";
        let p = VPath::from_segments(&[id, "project.origami"]).unwrap();
        assert_eq!(p.to_key(), format!("{id}/project.origami"));
        assert_eq!(p.file_name(), Some("project.origami"));
        assert_eq!(p.parent().unwrap().to_key(), id);
    }

    /// Cada regla tiene su test: quitar UNA hace fallar uno (se comprobó por mutación).
    #[test]
    fn rechaza_el_vacio() {
        assert_eq!(Segment::new(""), Err(PathError::Empty));
    }

    #[test]
    fn rechaza_los_segmentos_relativos() {
        assert_eq!(Segment::new(".."), Err(PathError::Relative));
        assert_eq!(Segment::new("."), Err(PathError::Relative));
        // `...` o `..x` son nombres válidos (no se salen de ninguna carpeta).
        assert!(Segment::new("...").is_ok());
        assert!(Segment::new("..x").is_ok());
    }

    #[test]
    fn rechaza_el_separador_unix() {
        assert_eq!(Segment::new("a/b"), Err(PathError::Separator));
        assert_eq!(Segment::new("/abs"), Err(PathError::Separator));
        assert_eq!(Segment::new("../x"), Err(PathError::Separator));
    }

    #[test]
    fn rechaza_el_separador_de_windows() {
        assert_eq!(Segment::new("a\\b"), Err(PathError::Separator));
        assert_eq!(Segment::new("..\\..\\windows"), Err(PathError::Separator));
    }

    #[test]
    fn rechaza_nul() {
        assert_eq!(Segment::new("a\0b"), Err(PathError::Nul));
        assert_eq!(Segment::new("\0"), Err(PathError::Nul));
    }

    #[test]
    fn rechaza_los_dos_puntos_de_unidad() {
        assert_eq!(Segment::new("C:"), Err(PathError::Colon));
        assert_eq!(Segment::new("C:evil"), Err(PathError::Colon));
        assert_eq!(Segment::new("file:stream"), Err(PathError::Colon));
    }

    #[test]
    fn join_valida_cada_segmento() {
        let r = VPath::root();
        assert!(r.is_root());
        assert_eq!(r.join("..").unwrap_err(), PathError::Relative);
        assert_eq!(r.join("a/b").unwrap_err(), PathError::Separator);
        assert_eq!(VPath::from_segments(&["ok", "..", "x"]).unwrap_err(), PathError::Relative);
        assert_eq!(r.parent(), None);
        assert_eq!(r.to_key(), "");
        assert_eq!(r.join("a").unwrap().to_string(), "/a");
    }
}
