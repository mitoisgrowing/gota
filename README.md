# Gota

Limpiador de RAM nativo de Windows, dibujado por CPU en una ventana de tinta. Mantiene sus propios muelles para aperturas, botones, arrastre y aterrizajes.

## Pulido y producto — 0.7.0

- Fluidez: los paneles ya no repintan toda la tinta al mover el ratón; Pantalla prueba los modos en segundo plano y los guarda; la gota arrastrada sigue al cursor más de cerca; el borde reacciona antes; guardar ajustes no bloquea fotogramas; la rueda de un touchpad avanza una herramienta por paso; los muelles se asientan antes y la gota se recoge antes al salir.
- Arranque con Windows: tarea programada creada con schtasks (XML) que apunta a una copia en Archivos de programa, solo modificable por un administrador. Ya no hay copia en %LOCALAPPDATA% ni PowerShell oculto en cada inicio. Herramientas del sistema por ruta absoluta y DLL solo desde System32.
- Instalación limpia: runtime de C estático (arranca sin VC++ redistribuible), información de versión en el .exe y «Desinstalar Gota…» en el menú del icono de la bandeja.
- Primer uso: si ya está abierta no vuelve a pedir permisos; si se cancela el aviso de UAC explica por qué no se abrió. Un fallo inesperado deja crash.log en la carpeta de ajustes.
- Archivos: funcionan con UAC desactivado; RAR nunca espera una contraseña; los errores dicen «Falló» en el idioma elegido.
- Pantalla: restaurar vuelve al modo guardado por Windows si el guardado por Gota falla, y no reintenta en cada arranque.
- Visual: todos los botones (Pantalla, Archivos incluidos) usan la misma pieza; Ajustes reparte sus márgenes; el selector de color muestra todas las muestras y marca la elegida; menos texto en Disco, Archivos y Pantalla; nombres más claros.

## Hz máximos y segundo plano — 0.6.2

- Cada resolución elige la frecuencia más alta que Windows enumere y acepte con CDS_TEST. Si rechaza la mayor, prueba la siguiente; 0/1 se consideran valores predeterminados del driver, no frecuencias conocidas. Un monitor de 160 Hz solo usará 160 Hz si ese modo concreto lo admite. Restaurar conserva la resolución y los Hz originales.
- El menú vuelve a recogerse al apartar el ratón. La apertura manual tiene un margen de tres segundos para acercarse y deja de retener el menú al entrar en él. El atajo vuelve a alternar abrir/cerrar tras usar los controles.
- El análisis de disco continúa al recoger Gota, volver al carrusel o moverla. Los resultados se reciben sin repintar ni mantener las animaciones del escáner cuando está oculto. Se conserva únicamente el resumen acotado; las máscaras de texto se liberan al recoger. Reabrir muestra progreso/resultados. Cancelar o salir del programa detiene el análisis.
- Las opciones pendientes de archivo también se conservan al recoger el menú; pulsar el botón de archivos permite retomarlas. Cancelar o ejecutar descarta el borrador de la interfaz.

## Modos compatibles — 0.6.1

La pantalla estirada descubre ahora resoluciones 4:3 reales del monitor elegido y valida el escalado antes de habilitarlas. Prioriza 1440 × 1080, 1920 × 1440 y 2880 × 2160 cuando existen; si faltan, muestra alternativas compatibles con su resolución real. Se escoge la frecuencia admitida más cercana a la actual. No crea resoluciones personalizadas ni promete 2K/4K en una pantalla que no las ofrezca. Conservar, Restaurar y la prueba de 15 segundos siguen disponibles.

En la pantalla principal comprobada, Windows acepta 1152 × 864, 1280 × 960 y 1400 × 1050; 1440 × 1080 no figura entre sus modos. Solo se ha ejecutado CDS_TEST, sin cambiar la resolución ni la frecuencia reales. Falta confirmar el resultado visual dentro de Roblox.

## Herramientas de tinta — 0.6.0

- Carrusel con una acción visible y un máximo de tres indicadores que se deslizan; añadir herramientas ya no alarga la fila de puntos. Nuevos iconos nativos y los mismos muelles de entrada/salida de Gota.
- Archivos: pulsa el icono para elegir un fichero o suelta un archivo/carpeta sobre la tinta. Antes de empezar aparece una tarjeta con nombre y ubicación de salida. Siempre se extrae a una carpeta nueva; un resultado existente recibe un nombre libre. Un elemento por operación. Dentro del analizador, soltar una carpeta inicia su análisis.
- La configuración de archivos participa en la rueda del carrusel: al volver se conserva el borrador durante la navegación abierta. El botón se hunde y recibe el papel antes de expandir sus opciones.
- Compresión ZIP o RAR, tres niveles y partes de 100 MB, 500 MB, 1 GB, 2 GB o casi 4 GB, además de no dividir. Crear RAR requiere WinRAR instalado; dividir ZIP requiere 7-Zip. Se usan sus ejecutables instalados, con un hilo y prioridad baja. ZIP sin dividir dispone de un auxiliar temporal .NET de Windows si falta 7-Zip (dos velocidades efectivas). ZIP/RAR/7z y el primer volumen .001 se reconocen para extraer; 7-Zip amplía los formatos disponibles. No se solicitan contraseñas. El trabajo usa el usuario normal de Explorer, aunque Gota esté elevada; el auxiliar termina al acabar y no añade un runtime a la interfaz.
- Pantalla: perfiles 4:3 de 1440 × 1080, 1920 × 1440 y 2880 × 2160. Son alturas 1080/1440/2160 en formato 4:3, no los modos 16:9 habituales de 2K/4K. Se solicita escalado estirado y solo se habilitan modos admitidos por Windows/controlador. No crea resoluciones personalizadas. Usa el modo de ventana sin bordes del juego; el resultado sigue dependiendo del juego y del escalado de la gráfica.
- Al probar un perfil tienes 15 segundos para pulsar Conservar; después puedes Restaurar. Se guarda el estado anterior y se intenta restaurar al cerrar Gota. Si el proceso se interrumpe, la siguiente apertura intenta recuperar la configuración guardada. Una restauración rechazada por el controlador conserva el respaldo.
- Disco: abre el selector con la flecha junto a la unidad, elige otro disco y pulsa Analizar, o suelta una carpeta con el panel abierto. Se recuperan los bloques de colores y puntos del primer panel, con entrada progresiva y una agitación discreta mientras analiza. La interfaz muestra solo el mapa, la categoría elegida y una recomendación; Archivos despliega los tres mayores con una expansión de la tinta. Pulsar un archivo abre su carpeta. El dibujo se detiene al asentarse y terminar el análisis.
- El analizador se inspira en el proyecto local DiscoClaro y en los vídeos aportados. Un solo hilo de baja prioridad, cancelable con Cancelar o al salir del programa, sin leer el contenido de los archivos ni crear un índice permanente. Conserva totales y hasta 24 rutas, no el árbol completo. Omite enlaces/junctions, recursos de nube y carpetas inaccesibles; se muestran las omisiones. Los tamaños son lógicos y pueden contar enlaces duros más de una vez; no son una auditoría exacta de bloques físicos.
- Las recomendaciones no determinan si un documento es útil ni autorizan borrarlo: las cachés pueden regenerarse, los programas se desinstalan y los archivos personales se revisan. Gota no borra automáticamente los resultados del análisis.
- Rendimiento: respuesta inmediata al movimiento real del ratón, sin despertar el dibujo por mensajes repetidos en la misma posición. Los textos alineados tienen una ruta rápida; se conserva la interpolación de posiciones fraccionales. Los paneles nuevos limitan su escala física para contener memoria y coste de dibujo. La presentación sigue el compositor de Windows: 144 Hz requiere monitor configurado a esa frecuencia y margen suficiente por fotograma; no se garantiza en todas las escalas o equipos.

- Orden de ventanas: se mantiene TOPMOST y se revisan cambios de primer plano y orden de ventanas. Solo se reposiciona si otra ventana superior visible se solapa; los eventos no fuerzan dibujo ni activan Gota. Una ventana Win32 no puede imponer una prioridad absoluta a overlays dibujados dentro del juego ni a otros planos especiales del sistema; falta verificar el caso concreto de Discord en juego.

## Limpieza del selector y color persistente — 0.5.4

- Corregidos los restos EN/ES al cerrar Ajustes: se restaura la capa limpia antes de repintar y los textos se recortan a la tinta.
- El cambio de color continúa aunque el menú esté recogido o la gota se mueva. Al finalizar, tanto el borde como el personaje del saludo conservan el color elegido; ya no queda congelado el negro anterior.
- Lanzamiento simplificado: sin onda adicional por el borde. Solo el rebote original y las dos gotas con impulso lateral. Se conserva la reacción inmediata del impacto.

## Forma original y oleaje continuo — 0.5.3

- Recuperada la silueta suave de las primeras versiones y su límite original de estiramiento (34 píxeles lógicos). Retirada la cola cónica y su extensión artificial.
- El personaje del borde derecho se refleja horizontalmente, incluidos ojos, inclinación y mirada. Conserva la forma aprobada del lado izquierdo y la misma zona de contacto.
- Retiradas las tres masas circulares de la apertura. El mar es una superficie continua con cresta y valle: la onda viaja por el borde, se ensancha y pierde fuerza gradualmente. El oleaje queda acotado y se desvanece suavemente hacia sus extremos.
- Se conservan el saludo manual, las partículas escasas, el cambio de color pausado y el impacto inmediato.

## Estela afinada y saludo manual — 0.5.2

- La cola termina en punta y comparte geometría entre vuelo, retorno y aterrizaje. Se elimina el círculo trasero y el segmento de grosor constante.
- Como máximo una gotita suelta a la vez, solo con movimiento rápido, con 800 ms entre emisiones. Mantiene su tamaño y se desvanece al caer, sin convertirse en polvo de un píxel. El cursor utiliza esa misma gotita en vez de un segundo sistema de partículas minúsculas.
- El cambio de color se expande desde la gota elegida aproximadamente el doble de despacio, con el mismo movimiento amortiguado y llegada continua.
- Ctrl + Alt + Shift + G muestra el saludo cuando Gota está recogida y libre, sin arrastre, limpieza ni aterrizaje. No reinicia un saludo activo ni altera el umbral/espera del aviso de RAM. Aleja el ratón de la gota para verlo completo: tocarla conserva el gesto de derretirse. Windows permite el atajo si la combinación está libre.

## Rebote inmediato — 0.5.1

- Las gotitas ya no quedan ocultas por los 280 ms de transformación del cuerpo al aterrizar. Se dibujan desde el contacto, conservando la transición continua de la gota principal.
- Recuperadas las dos gotas sencillas del principio: mismo tamaño discreto y trayectoria de subida y vuelta al borde. Su impulso lateral sigue el lanzamiento y la altura depende de la fuerza.
- El área de dibujo incluye su trayectoria completa para evitar cortes al desplazarse hacia los lados.

## Tinta más ligera y lanzamiento directo — 0.5.0

- Se retiran los cuatro ramales. El cursor produce una sola unión corta y tenue, durante un máximo de 200 ms y con tres segundos de descanso. Al navegar con la rueda se cancela para que no queden restos flotantes.
- Coger el fondo empieza al desplazar el cursor más de seis píxeles lógicos; mantenerlo quieto conserva la pulsación larga.
- Arrastre más directo y velocidad de lanzamiento calculada también con el último movimiento al soltar. El cuello se afina por tiempo y distancia; la bola sale mientras el borde termina de recogerse, sin esperar a su animación.
- Como máximo dos gotitas durante el arrastre, con menos frecuencia. Se conserva su caída independiente y el material mate.
- La masa visible se adapta hacia dentro en los extremos para evitar un corte plano; no cambia la posición guardada del impacto.
- Aproximación visual ligera inspirada en cohesión, tensión superficial y adelgazamiento por estiramiento: [Discrete Viscous Sheets](https://www.cs.columbia.edu/cg/DVS/). No es una simulación completa de fluidos. Sin nuevas dependencias ni mallas de partículas.

## Retirada del personaje — 0.4.2

Corregido exclusivamente el enlace final entre la retirada del personaje y el reposo en el borde: se conserva la extensión y velocidad del muelle, y la onda mantiene su fase y amplitud. Se elimina el reinicio del segundo rebote.

## Fusión continua y partículas — 0.4.1

- El personaje ya no se pinta sobre la tinta ni se une con un cuello: su silueta se funde con la misma superficie mediante un campo de distancia almacenado por escala. El borde se abulta, forma la gota y después aparecen los ojos; al retirarse vuelve a integrarse en la tinta.
- Filamentos cúbicos con grosor continuo y punta afinada. Los puntos de la simulación no se dibujan como círculos ni se suman abultamientos en cada unión.
- Las gotitas del arrastre conservan coordenadas globales y caen con gravedad. Se elimina el límite de distancia que las borraba; su región de dibujo se adapta para mantenerlas visibles hasta desvanecerse. Tras aterrizar siguen cayendo.
- La tinta del borde conserva su propio recorte de monitor, aunque la ventana temporal incluya partículas fuera de él. El dibujo de la bola y el de las gotitas se limita a regiones pequeñas. La superficie temporal se reutiliza y vuelve a su tamaño normal al terminar.
- El aterrizaje interpola durante 280 ms la última forma de la bola con la tinta del borde. También conserva y desvanece la parte que aún asoma al otro lado del borde, sin un cambio brusco de recorte.

## Rotura de tinta y aviso vivo — 0.4.0

- Al estirar demasiado, los filamentos se rompen: la parte desprendida conserva inercia, cae y se desvanece. Las gotas desprendidas dejan de ser atraídas al borde. La porción todavía unida a la tinta puede recogerse.
- Material mate uniforme con un contorno discreto, sin reflejos direccionales. Se eliminan las evaluaciones adicionales de normales en el dibujo del fondo y la gota.
- Al detectar RAM física ocupada ≥75 %, la gota-personaje asoma desde el borde, mira a ambos lados y se sumerge con oleaje y rebote. Al tocarla con el cursor se derrite y desvanece. La silueta procede del icono SVG de la app; se guarda una máscara por escala, sin reconstruirla por fotograma.
- Solo se consulta RAM cada 15 segundos en segundo plano. El gesto se muestra con la app recogida, sin arrastre ni limpieza en marcha. Espera al menos diez minutos y requiere que el uso haya bajado del 70 % para armar otro aviso. Los datos inválidos no disparan ni rearman el gesto. CPU/GPU siguen midiéndose solo en Rendimiento.
- El 75 % es un umbral visual solicitado, no un diagnóstico de presión ni una recomendación automática de limpiar. No inicia limpiezas.

## Ajustes visuales — 0.3.1

- Icono en blanco y negro: gota-personaje con ojos y silueta inclinada, conservando un dibujo claro en tamaños pequeños.
- Solo el selector EN / ES, centrado y de 54 × 16 píxeles lógicos, sin etiqueta exterior. El cambio de textos tiene fundido y desplazamiento suave con un muelle propio, también después de arrastrar y al invertir la selección.
- Nombres y navegación con Segoe Print del sistema. Los porcentajes y la información pequeña conservan una letra de lectura rápida. No se distribuyen archivos de fuentes.
- La tinta cercana al cursor usa cuatro filamentos con siete puntos cada uno, inercia, restricciones de longitud y rigidez de flexión. Cambian su curvatura y grosor al estirarse; al soltarlos se recogen y desprenden pequeñas gotas. La referencia se revisó fotograma a fotograma a sus 30 FPS nativos; la secuencia de verificación del renderizador se genera a 60 FPS.

## Tinta y movimiento — 0.3.0

- Hilos finos de tinta al rozar y estirar el contorno; se rompen en pequeñas gotas y se recogen con tensión e inercia. Durante el arrastre hay hasta tres gotas secundarias, de vida breve. El efecto se limita a la tinta; no dibuja sobre todo el escritorio ni cambia el cursor del sistema.
- Salpicaduras con la dirección tangencial del lanzamiento, gravedad hacia abajo y tensión hacia el borde. La intensidad del impacto modifica el rebote, la ola y el número de gotas (1–6); las sueltas suaves no salpican. Es un modelo visual acotado, no una simulación completa de fluidos.
- La explosión vuelve al borde por una trayectoria visible con cabeza e hilo de tinta; no desaparece para aparecer directamente en el destino.
- El anclaje reserva una franja de 72 píxeles lógicos sobre el límite inferior útil. Los impactos en esa zona se redirigen suavemente a un punto seguro; el borde inferior sigue deshabilitado.
- Icono nuevo: gota asimétrica verde petróleo sobre porcelana cálida. Silueta vectorial, sombreado suave e ICO con ocho resoluciones de 16 a 256 píxeles.

## Idioma — 0.3.0

Ajustes incluye un selector compacto EN / ES integrado en la tinta. Pulsa una opción o arrastra el selector: se desliza con un muelle, responde al hover y mantiene el contraste de las letras durante el movimiento. El inglés es el idioma inicial también al migrar configuraciones antiguas; la elección queda guardada junto al resto de ajustes. Cambia al instante el HUD, los nombres de colores/tamaños, los avisos de inicio, Rendimiento y la bandeja.

## Rendimiento y RAM — 0.2.1

Rueda sobre el HUD hasta el icono de barras «Rendimiento» y pulsa. Se despliega dentro de la misma tinta:

- CPU, RAM y GPU, una actualización por segundo mientras está abierto este apartado. CPU/GPU esperan dos muestras; si un contador no está disponible se muestra «—».
- Panel compacto de 200 × 140: porcentajes sin cajas, memoria disponible, caché incluida y un aviso breve. La memoria comprometida se sigue midiendo para detectar presión aunque ya no ocupa espacio en el panel.
- Orientación según disponibilidad y presión de memoria. No hay limpieza automática ni un temporizador que vacíe la RAM. Se conserva la limpieza manual.

La caché standby ya está incluida en la memoria disponible y no se suma como RAM extra. GPU muestra el motor más ocupado, agrupando los procesos del mismo motor; con varias GPU se toma el máximo. Las lecturas dependen de los contadores y del controlador de Windows.

El muestreo se ejecuta en un único hilo de fondo y se cancela al salir del apartado, cerrar el panel o empezar a arrastrar. No se ejecutan PowerShell/WMI ni procesos externos para las muestras.

La gota flotante conserva coordenadas y velocidad al cruzar monitores contiguos. El tamaño se interpola si cambia el DPI y los lanzamientos continúan por las uniones internas. El anclaje mantiene su recorte al área útil y el borde inferior sigue deshabilitado.

## Uso — 0.6.0

- Acerca el ratón a la tinta: reacciona suavemente desde 180 píxeles lógicos; el panel se abre al llegar al borde.
- Rueda sobre el HUD para cambiar de acción. Clic para limpiar. Mantén pulsada cualquier zona libre del fondo para arrastrar y lanzar, también en Ajustes y en la paleta; los botones conservan su propia acción.
- Se ancla arriba, a izquierda o a derecha. El borde inferior está deshabilitado y el anclaje respeta el área útil, excluyendo la barra de tareas.
- Se conserva el punto de impacto, incluso casi en una esquina. La tinta se adapta al límite y los controles se desplazan hacia dentro lo necesario para caber. Se guardan monitor y posición al aterrizar y al salir.
- Ajustes → color: paleta de 16 gotas asimétricas. El nombre aparece al pasar el ratón; un clic aplica el color con una expansión líquida desde la gota elegida y rebote del contorno. Usa el mismo material de tinta y los mismos muelles del resto de la interfaz. Las gotas siguen al ratón con inercia y deformación local; la elegida se absorbe y deja de aparecer como muestra. Los textos y controles comparten parallax con posiciones fraccionarias para evitar saltos de píxel. Pulsa «‹ Ajustes» o usa la rueda para volver.
- Ajustes → tamaño: el mismo botón recorre seis tamaños, sin otro menú: Normal, Grande, Enorme, Titán, Gigante y Colosal. Se limita a lo que cabe en la pantalla.
- Ctrl + Alt + G muestra/oculta manualmente el panel. Juegos permite elegir Permitir, Retraso o Nunca; Permitir es el valor inicial. El cursor confinado a un monitor ya no se considera necesariamente capturado. No se ha probado directamente en Fortnite ni se garantiza composición sobre modos exclusivos que omitan el escritorio.
- Bandeja: clic para abrir, clic derecho para Ajustes/Salir. El tooltip identifica Gota 0.6.0. El icono se recupera si Windows lo pierde o se reinicia Explorer.

Configuración en %APPDATA%/Gota, con sustitución atómica de archivos. Las posiciones antiguas en el borde inferior se trasladan a un lateral. Si un monitor ya no está conectado, se usa el más cercano al ancla guardada.

## Compilar y verificar

Necesita Rust y las herramientas MSVC. El icono procede de icon.svg; se regenera con Node.js, sin paquetes:

~~~powershell
node icon.mjs
cargo test --offline
cargo clippy --offline --all-targets -- -D warnings
cargo build --release --offline
~~~

Revisión gráfica y medición opcional del renderizador:

~~~powershell
$env:GOTA_REVIEW_DIR = "$PWD/target/review"
cargo test --release --offline render_review -- --ignored --nocapture
~~~

La prueba opcional tray_shell_round_trip requiere un escritorio interactivo con Explorer. Crear %TEMP%/gota_fps.txt antes de arrancar activa el registro de tiempos de fotograma.

Los buffers se dimensionan según el tamaño seleccionado y se reutilizan; las áreas grandes usan hasta cuatro trabajadores persistentes. No se fuerza el vaciado del working set al cerrar el panel. Consulta [AUDITORIA.md](AUDITORIA.md) para las comprobaciones y límites.

## Inicio con Windows

Al activar Inicio se copia el ejecutable a %LOCALAPPDATA%/Gota/Gota.exe y se registra una tarea de inicio de sesión para el usuario actual, con permisos elevados e interfaz visible. Permite batería, no corta la aplicación al cambiar a batería y no impone el límite predeterminado de 72 horas. La tarea se verifica antes de mostrar Inicio: sí; un fallo se muestra como Inicio: error. Si ya estaba activada, al abrir esta versión se actualizan la copia estable y la tarea. Si estaba desactivada, se respeta. No hace falta conservar la carpeta de descarga después de activarlo.
