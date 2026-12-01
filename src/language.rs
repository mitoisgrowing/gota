#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Language { #[default] English=0, Spanish=1 }
impl Language {
    pub fn from_setting(value:Option<f32>)->Self {
        if value==Some(1.0) {Self::Spanish} else {Self::English}
    }
    pub fn tr(self,spanish:&str)->&str {
        if self==Self::Spanish {return spanish;}
        match spanish {
            "Limpiar toda la RAM"=>"Clean all RAM", "Vaciar caché en espera"=>"Clear standby cache",
            "Vaciar procesos"=>"Trim process memory", "Aligerar apps abiertas"=>"Trim open apps", "Falló"=>"Failed", "Ajustes"=>"Settings", "Rendimiento"=>"Performance",
            "Sin analizar"=>"Not scanned", "Archivos"=>"Files", "Menos"=>"Less", "Elige un disco y pulsa Analizar"=>"Choose a drive, then Scan", "Analizando"=>"Scanning", "Parcial"=>"Partial",
            "Analizados"=>"Scanned", "Desinstalar apps"=>"Uninstall apps",
            "‹ Cancelar"=>"‹ Cancel", "Extraer"=>"Extract", "Comprimir"=>"Compress", "Formato"=>"Format", "Carpeta nueva"=>"New folder", "Compresión"=>"Compression", "Partes"=>"Parts", "Sin dividir"=>"No splitting",
            "Rápido"=>"Fast", "Equilibrado"=>"Balanced", "Compacto"=>"Compact", "Nombre y ubicación"=>"Name and location", "Nombre y ubicación de salida"=>"Output name and location",
            "Siempre dentro de una carpeta nueva"=>"Always inside a new folder", "El tamaño final depende del contenido"=>"Final size depends on the contents",
            "RAR requiere WinRAR instalado"=>"RAR needs WinRAR installed", "Dividir ZIP requiere 7-Zip"=>"Split ZIP needs 7-Zip", "Extraer este formato requiere 7-Zip"=>"This format needs 7-Zip",
            "Elige un destino fuera de la carpeta original"=>"Choose a destination outside the source folder",
            "Analizar disco"=>"Disk analyzer", "Disco"=>"Disk", "Juegos"=>"Games", "Medios"=>"Media", "Documentos"=>"Documents", "Desarrollo"=>"Developer", "Cachés"=>"Caches", "Sistema"=>"System", "Otros"=>"Other",
            "libres"=>"free", "Analizar"=>"Scan", "Cancelar"=>"Cancel", "Revisar limpieza"=>"Review cleanup", "archivos"=>"files", "omitidos"=>"skipped",
            "Son archivos personales. Revisa antes de borrar."=>"Personal files: review before deleting.",
            "Caché regenerable: cierra la app antes de revisarla."=>"Rebuildable cache: close the app before reviewing.",
            "Archivos de sistema: no borrar manualmente."=>"System files: do not delete manually.",
            "Usa el desinstalador para quitar apps o juegos."=>"Use the uninstaller to remove apps or games.",
            "Puede regenerarse. Revisa el proyecto antes de borrar."=>"Can be rebuilt: review the project before deleting.",
            "Pantalla"=>"Display", "Conservar"=>"Keep", "Restaurar"=>"Restore", "Juego: ventana sin bordes"=>"Game: borderless window",
            "Elige un perfil"=>"Choose a profile", "Modo no compatible"=>"Mode unavailable", "Sin modos 4:3 compatibles"=>"No compatible 4:3 modes", "No se pudo aplicar"=>"Could not apply", "No se pudo guardar"=>"Could not save",
            "Confirma en 15 segundos"=>"Confirm within 15 seconds", "Perfil activo"=>"Profile active", "No se pudo restaurar"=>"Could not restore", "Pantalla restaurada"=>"Display restored",
            "Comprimir o extraer"=>"Compress or extract", "Pantalla estirada"=>"Stretched display", "Listo"=>"Done",
            "Salir de Gota"=>"Quit Gota",
            "Desinstalar Gota…"=>"Uninstall Gota…", "Quitar estirado"=>"Remove stretch",
            "¿Qué canción es?"=>"What song is this?", "Canción"=>"Song", "No la encuentro"=>"Couldn't find it", "Prueba a elegir solo el título"=>"Try selecting just the title",
            "Escuchando… · si ves el nombre, selecciónalo · clic para seguir · Esc para salir"=>"Listening… · select the song's name if you see it · click to go on · Esc to cancel", "Escuchando el audio"=>"Listening to the audio", "Tus botones"=>"Your buttons", "Arrastra para ordenar"=>"Drag to reorder", "Guardar"=>"Save", "La busco con Google Lens en tu navegador"=>"Searching it with Google Lens in your browser",
            "Leyendo la pantalla"=>"Reading the screen", "Buscando en el catálogo"=>"Searching the catalogue", "Romanizando el título"=>"Romanizing the title", "Portada y enlaces"=>"Artwork and links",
            "¿Quitar Gota de este equipo? Se borran el inicio con Windows, la copia instalada y los ajustes."=>"Remove Gota from this PC? This deletes the startup task, the installed copy and the settings.",
            "Gota ya está abierta: acerca el ratón al borde donde la dejaste, o usa su icono junto al reloj."=>"Gota is already running: move the pointer to the edge where you left it, or use its icon next to the clock.",
            "Gota necesita permiso de administrador para vaciar la memoria de Windows. Vuelve a abrirla y acepta el aviso."=>"Gota needs administrator permission to free Windows memory. Open it again and accept the prompt.", "Salir"=>"Quit", "‹ Ajustes"=>"‹ Settings", "‹ Volver"=>"‹ Back",
            "Normal"=>"Normal", "Grande"=>"Large", "Enorme"=>"Huge", "Titán"=>"Titan", "Gigante"=>"Giant", "Colosal"=>"Colossal",
            "Permitir"=>"Allow", "Retraso"=>"Delay", "Nunca"=>"Never",
            "Inicio: …"=>"Startup: …", "Inicio: error"=>"Startup: error", "Inicio: sí"=>"Startup: on", "Inicio: no"=>"Startup: off",
            "Tinta"=>"Ink", "Leche"=>"Milk", "Azul noche"=>"Midnight", "Lavanda"=>"Lavender", "Cereza"=>"Cherry",
            "Melocotón"=>"Peach", "Miel"=>"Honey", "Limón"=>"Lemon", "Menta"=>"Mint", "Turquesa"=>"Teal",
            "Cielo"=>"Sky", "Grafito"=>"Graphite", "Ciruela"=>"Plum",
            "Idioma"=>"Language", "Disponible: —"=>"Available: —", "GB disponibles"=>"GB available",
            "Caché: —"=>"Cache: —", "GB de caché incluidos"=>"GB cache included",
            "Comprobando memoria"=>"Checking memory", "Compromiso alto: revisa tus apps"=>"High commit: check your apps",
            "Poca RAM: revisa tus apps"=>"Low RAM: check your apps", "RAM ajustada: vigila el uso"=>"RAM is getting tight",
            "RAM con margen"=>"Memory has room",
            "Gota ya está abierta. Cierra la versión anterior con el botón de apagado de la gota, o desde el Administrador de tareas > Gota > Finalizar tarea. Después vuelve a abrir esta versión."=>
                "Gota is already running. Quit the previous version using its power button, or open Task Manager > Gota > End task. Then open this version again.",
            _=>spanish,
        }
    }
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn english_is_default_and_old_or_invalid_settings_are_safe() {
        for value in [None,Some(0.0),Some(2.0),Some(-1.0),Some(f32::NAN)] {
            assert_eq!(Language::from_setting(value),Language::English);
        }
        for language in [Language::English,Language::Spanish] {
            assert_eq!(Language::from_setting(Some(language as u8 as f32)),language);
        }
        assert_eq!(Language::English.tr("Ajustes"),"Settings");
        assert_eq!(Language::Spanish.tr("Ajustes"),"Ajustes");
        assert_eq!(Language::English.tr("GPU"),"GPU");
    }
}
