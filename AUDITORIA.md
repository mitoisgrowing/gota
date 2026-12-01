# Auditoría y correcciones de Gota 0.6.2

14 de noviembre de 2026.

## Hz máximos, recogida y escáner en segundo plano — 0.6.2

- Sustituida la ordenación por distancia a los Hz actuales por frecuencia descendente para cada resolución. Se valida cada candidato; un rechazo prueba la siguiente frecuencia, y los predeterminados 0/1 se consideran al final. Se declara explícitamente DM_DISPLAYFREQUENCY. Prueba con 60/144/160 Hz, rechazo de 180 Hz, modos predeterminados y ninguna opción válida.
- Validación CDS_TEST fuera del aislamiento: DISPLAY1 admite 144 Hz en 1152 × 864, 1280 × 960 y 1400 × 1050; DISPLAY5 admite 60 Hz en 1440 × 1080. Se verifica que modo/frecuencia actuales no cambian. No se ha probado un monitor físico de 160 Hz ni aplicado resoluciones durante esta revisión.
- Causa del menú fijo: manual_open impedía acumular tiempo fuera. Se libera al entrar con el ratón y tiene un máximo de tres segundos de acercamiento; después se mantienen los tiempos de recogida normales. Ctrl+Alt+G cierra un menú activo aunque ya no esté retenido manualmente. La limpieza en curso conserva su comportamiento.
- La propiedad del trabajo de disco pasa al ciclo de vida de la app: close/rest, volver al carrusel y empezar un arrastre conservan Scan. Solo finalizar, Cancelar, reemplazar análisis o salir lo liberan. El buzón se procesa antes de las salidas tempranas del tick, incluso con Gota recogida. No activa el dibujo ni crea textos ocultos. Las desconexiones se tratan como resultados parciales; la memoria conserva como máximo ocho totales y 24 rutas.
- Las máscaras de disco se liberan al recoger; reabrir reconstruye la vista con el resultado recibido. Se conserva además el borrador de archivos para evitar que la nueva recogida automática descarte sus opciones.
- Pruebas de recogida tras entrada/salida, expiración de apertura manual, atajo, análisis real de una carpeta de prueba que sobrevive a rueda/close/rest, recepción sin animaciones ni máscaras y reapertura. Prueba adicional de borrador tras recoger. Suite: 88 aprobadas, 10 ignoradas; Clippy y build Release correctos.

## Perfiles de pantalla reales — 0.6.1

- Causa confirmada de los tres botones desactivados: DISPLAY1 (1920 × 1080, 144 Hz) no enumera 1440 × 1080, 1920 × 1440 ni 2880 × 2160. La selección anterior exigía esas tres dimensiones exactas.
- Se enumeran los modos 4:3 reales con la profundidad de color actual, se conserva posición/orientación y se prueba explícitamente DMDFO_STRETCH con CDS_TEST. Cada resolución conserva la frecuencia válida más cercana a la actual; se admiten los valores de frecuencia 0/1 como predeterminados de Windows. No se aplican modos no enumerados ni cambios de escalado indirectos.
- Los presets originales se priorizan cuando están disponibles. Los huecos se completan con alternativas reales distintas; los rótulos muestran siempre las dimensiones correspondientes. Se corrige también el estado antiguo de error al reabrir el panel.
- Prueba no destructiva fuera del aislamiento (el aislamiento rechazaba incluso CDS_TEST del modo actual): DISPLAY1 acepta 1152 × 864, 1280 × 960 y 1400 × 1050; DISPLAY5 acepta 1440 × 1080 con el escalado solicitado. Se comprueba que dimensiones/frecuencia actuales no cambian. No se ha aplicado ninguna resolución ni alterado Roblox durante la revisión.
- Pruebas puras de selección: alternativas cuando faltan presets, prioridad de los tres originales, deduplicación y lista vacía. Se mantienen copia previa, confirmación de 15 segundos y restauración. Falta validar la presentación real dentro del juego.

## Herramientas y consumo acotado — 0.6.0

- Nuevos módulos files.rs, display.rs y disk.rs, sin nuevas dependencias de Cargo. Se amplían características del windows-sys ya instalado para diálogos y tipos de unidad. El render sigue siendo Rust/Win32, sin navegador ni runtime de UI adicional.
- Archivos configurables en la tarjeta de tinta: formato ZIP/RAR, nivel, volúmenes, nombre y ubicación. La extracción crea una carpeta nueva; la compresión trabaja en staging y publica con MoveFile sin sustituir salidas anteriores. El token de usuario normal de Explorer conserva separado el trabajo de los privilegios de limpieza. Se usan 7-Zip/WinRAR instalados con un hilo y prioridad baja; alternativa ZIP con auxiliar .NET temporal compilado con el compilador incluido en Windows. No se redistribuyen estos motores. RAR sin WinRAR y ZIP dividido sin 7-Zip muestran su requisito. Pruebas Unicode, colisiones, listado y volúmenes; se validan rutas/nombres y enlaces del listado antes de extraer con 7-Zip y entradas ZIP en el auxiliar. El lector de RAR de WinRAR, cuando falta 7-Zip, conserva las validaciones de ese motor.
- Arrastre clásico WM_DROPFILES con DragFinish y filtros específicos de integridad para Explorer. Un elemento por operación; el diálogo permite elegir un archivo si no se usa arrastre. Falta verificar manualmente el intercambio Explorer → Gota elevada y el broker de token en la sesión interactiva.
- Perfiles de pantalla mediante EnumDisplaySettings/CDS_TEST antes de aplicar; se preservan posición, orientación y profundidad de color, eligiendo la frecuencia disponible más cercana a la anterior. Modos no admitidos no se aplican. Copia persistente previa, prueba de 15 segundos, Conservar/Restaurar y recuperación en la siguiente apertura tras una interrupción. No se han cambiado los modos reales del usuario durante estas pruebas. El estirado efectivo depende del driver y del modo del juego; no modifica ni inyecta código en Fortnite/Counter-Strike.
- Escáner inspirado en A:\DiscoClaro\DiscoClaro.cs: clasificación de sistema, apps/juegos, medios/documentos, desarrollo y cachés. Se evita copiar las reglas generales que calificaban cualquier .tmp/log como seguro. Datos personales y dependencias de proyectos siguen requiriendo revisión.
- Recorrido iterativo con profundidad máxima de 128, sin seguir enlaces ni hidratar nube; un hilo con prioridad baja y pequeñas cesiones periódicas. Canal acotado a una actualización y como máximo cuatro envíos por segundo; solo ocho totales y tres rutas por categoría. Se cancela al salir del panel. Los resultados parciales y las omisiones están identificados. No hay eliminación automática de archivos del análisis.
- Cifras y listas se rasterizan solo cuando cambia su texto o escala. Las leyendas, títulos y acciones usan la tipografía de tinta existente; los números mantienen la fuente de lectura. Mapa de áreas con puntos y bloques mates, recuperado por elección expresa del usuario. Divisiones de ocho categorías, aparición progresiva de puntos, agitación acotada durante el análisis y regreso al reposo sin animación permanente. Sin leyenda extensa: categoría activa y recomendación, con archivos desplegables dentro de la tinta. Selector de unidades explícito y compacto.
- Optimización del raster: descarte conservador de regiones transparentes sin elementos añadidos; texto alineado sin cuatro muestras bilineales; movimiento profundo dentro de tinta opaca no invalida su capa. Se mantienen el camino fraccional y el detalle del contorno. Los paneles informativos nuevos se limitan a escala física 2 para evitar superficies enormes. Sin recortes periódicos del working set.
- Se verifican el límite de tres indicadores, hit areas, regreso de paneles, cancelación, memoria estructural acotada, rutas, clasificación y equivalencia del texto. Las mediciones de tools_review son coste de dibujo en el renderer nativo, sin prometer FPS presentados ni consumo total de una sesión de juego. Falta la prueba manual de 144 Hz, arrastre y cambios reales de pantalla en Fortnite/CS.

- Z-order: retirado el SetWindowPos incondicional de cada presentación. Hooks de primer plano y visibilidad/orden de ventanas (sin inyectar código) despiertan una revisión; se filtran objetos hijos de accesibilidad y se agrupan avisos repetidos. La comprobación periódica de respaldo solo reposiciona si otra ventana TOPMOST externa visible se solapa. No roba foco, no fuerza fotogramas y respeta diálogos del mismo proceso. Prueba de filtrado/coalescencia y de ausencia de activación del renderer. No demuestra prioridad absoluta sobre el overlay inyectado de Discord; pendiente prueba en juego.

- Legibilidad: ajuste por anchura real rasterizada para nombres, valores, cabeceras y pies de herramientas, con elipsis en nombres extensos. Las recomendaciones se envuelven en líneas completas; filas, acciones y márgenes inferiores reservan su altura. Pruebas en español/inglés a escalas 1 / 1,5 / 2 con nombres Unicode largos y contadores extremos.

- Archivos en el carrusel: la rueda cambia de herramienta y vuelve al borrador con sus opciones intactas mientras la interfaz siga abierta. Recibir un fichero hunde el propio botón, abre una ranura y oculta el papel al entrar; después comienza la expansión del formulario. Se interrumpe al navegar, sin iniciar ninguna operación por la animación. Prueba de ida/vuelta en la rueda y recepción antes de expansión.

### Mediciones de la revisión 0.6.0

- Prueba aislada del renderer nativo, escala física 1,5: working set aproximado de 12,1 MiB con el HUD, 17,0 MiB con el panel de disco antes de la simplificación compacta y 12,3 MiB al regresar; memoria privada 4,8 / 9,8 / 4,9 MiB. Incluye el ejecutable de pruebas, no una sesión real de juego ni la compresión de archivos. El uso total puede variar por DPI, cachés y carga de Windows.
- tools_review en Release: tras simplificar el gráfico y reutilizar la capa opaca, el panel de disco quedó aproximadamente entre 1,5 y 2,7 ms de mediana en la última ejecución del panel compacto (p95 de 2,1–3,9 ms); las mediciones anteriores al ajuste eran de 8–24 ms según escala. El percentil 95 y el HUD grande siguen variando con carga y DPI; no es una garantía de 144 FPS presentados.
- Se comprueban categorías vacías, proporciones y límites del mapa, hit testing, equivalencia del texto alineado y que el movimiento profundo no invalida el fondo. El límite de memoria de la prueba nativa exige que el panel nuevo no añada 32 MiB de memoria privada al HUD de prueba.

- Validación final: 83 pruebas automáticas aprobadas y 9 pruebas manuales/de render ignoradas en la suite ordinaria; tools_review, native_memory_review y file_receive_review ejecutadas expresamente. Clippy sin avisos y build Release correctos. Workers del ejecutable portable comprobados con ZIP/RAR y nombres Unicode; falta probar la ruta del broker desde la UI elevada en juego.

Referencias del orden de ventanas: [SetWindowPos](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowpos) y [WinEvents](https://learn.microsoft.com/en-us/windows/win32/winauto/event-constants).

## Textos residuales, color y rebote — 0.5.4

- Los controles podían dibujar texto fuera del rectángulo del fondo durante la contracción. Al reconstruir el fondo solo se limpiaba su rectángulo anterior, dejando esos píxeles en la superficie y luego en la caché. Se restaura la capa de tinta limpia antes de cada reconstrucción; el texto EN/ES y los valores de Ajustes usan también la máscara interior.
- La edad de las expansiones de color solo avanzaba en la rama del menú activo. Se mueve al avance común del fotograma, antes de los retornos de reposo, arrastre y vuelo. La rama recogida sigue dibujando hasta finalizar el cambio, actualizando theme_base y vaciando las transiciones. No se altera la duración pausada ni la selección guardada.
- El personaje sigue usando la misma superficie y paleta del borde, sin colorear una máscara negra aparte. Una prueba cambia a Coral, cierra inmediatamente, espera y comprueba píxeles de tinta coloreados durante el saludo.
- Eliminado el pulso de oleaje adicional en los impactos lanzados. Se recuperan la amplitud inicial, velocidad cero y amortiguación del rebote de la primera versión (1+1,2×fuerza; k=200, c=10). Las dos gotas conservan dirección, altura y salida inmediata. Las ondas suaves de una suelta lenta y del saludo permanecen separadas del lanzamiento.
- Pruebas: cierre animado de Ajustes en borde lateral y superior comparado píxel a píxel con un fotograma limpio; cambio de color terminado en reposo y reflejado en el saludo; impacto sin onda adicional y con exactamente dos gotas. Se mantienen las pruebas de máscara, espejo, idioma y continuidad.

## Recuperación de silueta, reflejo y mar — 0.5.3

- Recuperada del primer commit la fórmula de fusión suave y el límite de 34 píxeles lógicos de retraso de la cola. Se mantiene en un único evaluador compartido por vuelo, retorno y aterrizaje. Eliminadas la punta cónica y la prolongación artificial añadidas en 0.5.2.
- Reflejo horizontal del campo de distancia del personaje en el borde derecho. Los ojos reflejan posición, mirada e inclinación con el mismo signo. La zona de contacto utiliza el campo reflejado existente.
- Eliminados los tres satélites circulares de la apertura y sus parámetros aleatorios. El borde se deforma mediante un pulso continuo con cresta y valle, propagación lateral y ensanchamiento temporal; amplitud amortiguada por los muelles o el tiempo de impacto. Envolvente espacial con valor y pendiente nulos a 260 píxeles lógicos, evitando el recorte de una onda aún visible.
- Menor altura de oleaje fuerte para que la cresta sea ancha y continua. Las dos gotas de impacto siguen siendo independientes e inmediatas. Es una aproximación visual viscosa, sin simulador completo de fluidos ni costes de malla.
- Pruebas: equivalencia numérica de la silueta con la versión inicial, comparación de todos los canales de cada píxel entre personaje izquierdo y derecho reflejado, propagación/valle/continuidad/escala y desaparición de las ondas. Se conserva la continuidad del aterrizaje y la retirada del personaje.

## Estela, partículas y saludo — 0.5.2

- Silueta compartida de elipse y cola cónica tangente, terminada en radio cero; el extremo sustituye el volumen del círculo trasero. Sin disco secundario ni hilo de anchura fija. El aterrizaje conserva el extremo y su desplazamiento, evitando recrear el bulto al tocar el borde.
- Un solo buffer fijo para la gota desprendida del cursor y del arrastre. Máximo una, emisión por encima de 1300 píxeles lógicos/s durante el movimiento y espera de 800 ms. La rotura del cursor solo emite al superar 22 píxeles de estiramiento. Caída global y recorte independiente conservados.
- La partícula conserva un tamaño legible y forma ligeramente alargada; su opacidad disminuye suavemente durante los últimos 350 ms. Ya no se reduce a un punto. Se elimina el sistema separado de partículas minúsculas del cursor.
- Velocidad temporal del color de 0,65 a 0,32: aproximadamente el doble de duración, desde el mismo origen y sin alterar el color final ni la selección rápida de otro tono.
- Atajo global adicional Ctrl+Alt+Shift+G con MOD_NOREPEAT, registro y liberación de Win32. No sustituye Ctrl+Alt+G. El saludo comparte el estado real de Attention y deja intacta la política de RAM; solo se inicia en reposo y sin captura del cursor.
- Pruebas nuevas de estrechamiento monótono de la cola, rotación, densidad y espera de partículas, opacidad, estado de reposo y saludo sin alterar rearme ni enfriamiento de RAM. Comprobada también la continuidad del primer fotograma del aterrizaje.
- Pendiente probar el atajo y la sensación visual en la sesión interactiva del usuario; otra aplicación puede tener registrada la misma combinación.

## Gotitas al contacto — 0.5.1

- Causa del retraso: la interpolación del campo de distancia de aterrizaje incluía las partículas. Fuera del cuerpo entrante su distancia positiva ocultaba las gotas hasta el final de los 280 ms.
- Las dos gotas se unen después de interpolar el cuerpo, con el mismo material y sin temporizador de espera. Se conserva la comparación del primer fotograma del cuerpo sin partículas.
- Recuperada la pareja simple de la versión inicial, con impulso tangencial proyectado según el borde y la velocidad del lanzamiento. Mayor fuerza produce mayor altura; la gravedad conserva dirección de pantalla y la cohesión devuelve las gotas al borde.
- El límite de rasterizado incluye las gotas activas, además del margen del cuerpo. Sin nuevas asignaciones ni dependencias; dos gotas en lugar de hasta seis.
- Prueba de píxeles opacos en ambas gotas desde el contacto y a 8/16 ms, en los tres bordes y escalas 1/2; comprueba que el cuerpo solo no cubre esos puntos. Se mantienen las pruebas de dirección, fuerza y regreso.

## Simplificación y respuesta — 0.5.0

- Eliminado el sistema de cuatro cadenas y sus restricciones. Una única curva cúbica de grosor variable, muestreada en un buffer fijo, sustituye los ramales. La distancia se evalúa sin iteraciones de Newton ni uniones abultadas entre muestras.
- El gesto del cursor exige movimiento rápido junto al contorno, dura hasta 200 ms y espera tres segundos antes de repetirse. Solo puede dejar una gotita diminuta; la rueda reinicia el efecto al cambiar de sección.
- Coger el fondo empieza al desplazar el cursor más de seis píxeles lógicos; mantenerlo quieto conserva la pulsación larga.
- Muelles del arrastre más rápidos y amortiguados; se incorpora la última muestra del cursor al soltar. El cuello se pinza antes por tiempo o extensión, independientemente de la retirada del fondo. La región temporal permite que la bola cruce el monitor sin copiar el plano del borde al vecino.
- Dos gotas de arrastre en lugar de tres y separación mínima de 180 ms. Sin cambios en su gravedad ni en su vida limitada.
- Centro de la masa visible limitado por su extensión y mezcla al borde, manteniendo la fracción guardada. Se amplía el margen de los controles para evitar el corte inferior plano.
- Referencias primarias: [Discrete Viscous Sheets](https://www.cs.columbia.edu/cg/DVS/) y [Position Based Fluids](https://matthias-research.github.io/pages/publications/pbf_sig_preprint.pdf). Se toma la cohesión, el adelgazamiento y la estabilidad como guía visual; no se implementa PBF ni una simulación CFD.
- Verificación: 56 pruebas automáticas pasan; seis comprobaciones opcionales se ejecutan aparte o necesitan sesión interactiva. Clippy sin avisos. Revisiones rasterizadas de navegación, cursor y vuelo. Pendiente comprobar la sensación del lanzamiento con el ratón y los dos monitores físicos.

## Enlace final del personaje — 0.4.2

- El final de Attention conserva el valor y la velocidad de su muelle. El reposo recibe esa extensión y velocidad con la misma escala geométrica, en lugar de crear un bulto nuevo con impulso positivo.
- Se conserva la fase de la onda al cambiar al decaimiento final, igualando su amplitud inicial. La mezcla del contorno del personaje se reduce solo durante la retirada para que no deje un pequeño resto al desactivar la figura.
- Prueba específica: extensión continua en el fotograma de enlace, velocidad todavía de entrada y fase de onda conservada. Comprobadas las pruebas del estado del aviso y revisados los últimos fotogramas de la secuencia a 60 FPS.

## Fusión, recorte de partículas y aterrizaje — 0.4.1

- El personaje usa un campo de distancia con interpolación bilineal, almacenado una vez por escala y combinado antes de sombrear la tinta. Se elimina el cuerpo pintado por encima y su unión por esfera/cuello; la base se ensancha junto al borde y los ojos aparecen al aflorar.
- Filamentos Hermite cúbicos precomputados por fotograma, anchura suave sin oscilaciones por nodo, búsqueda local de distancia y una sola unión con la masa principal. Se elimina la bola grande en la punta.
- Quitado el descarte instantáneo a 84 unidades de la bola. Las tres gotitas de arrastre caen de forma independiente, con amortiguación y vida de 550 ms. No se borran al aterrizar.
- Región temporal adaptada a bola y partículas; capacidad reutilizada y crecimiento amortizado. El eje del borde se calcula desde el monitor real, no desde el extremo del bitmap. El fondo se recorta al monitor propietario para evitar rectángulos en el vecino; las partículas se dibujan aparte en regiones pequeñas. Se limpian los píxeles anteriores al mover la región.
- Se guarda la elipse, orientación y cola visibles del vuelo. El primer fotograma anclado coincide con esa forma y se transforma en 280 ms; la parte fuera del monitor se desvanece de forma acotada. Se desactiva el atajo de tinta plana durante esa transformación para que no rellene píxeles de la forma final antes de tiempo.
- Pruebas añadidas de continuidad de anchura, campo firmado, fusión ancha con el borde, visibilidad de gotas lejanas antes/después de anclar, transparencia fuera del monitor y equivalencia de alfa entre el último vuelo y el primer anclaje. Revisiones sintéticas a 60 FPS de aparición, contacto, filamentos y lanzamiento completo. Pendiente la comprobación manual de la sensación en los monitores físicos.

## Rotura, material mate y aviso de RAM — 0.4.0

- Eliminada la fuerza al ancla de las gotas desprendidas. Al romper la membrana se liberan sus extremos, conservando velocidad limitada e integrando gravedad y amortiguación. Las restricciones internas mantienen el hilo unido durante la caída; caduca en 0,65 s. Se evita enganchar una nueva membrana mientras cae la anterior.
- Material sin iluminación direccional: solo tinta plana y un contorno uniforme de baja intensidad. El fondo, la bola y la explosión ya no calculan dos muestras extra de distancia para obtener normales.
- Aviso visual al 75 %: consulta GlobalMemoryStatusEx cada 15 s, rearme por debajo del 70 %, espera de 600 s, pendiente hasta que la app esté recogida y libre. Sin worker de CPU/GPU adicional ni lectura de archivos por fotograma. Un fallo de lectura no rearma el aviso.
- Personaje grande derivado del contorno real del icono, rasterizado una vez por escala. Muelles de elevación y mirada, parpadeo, unión al borde y oleaje. El contacto produce desvanecimiento y aplastamiento al hundirse; abrir la app cancela el personaje conservando el tiempo de espera. La animación termina con el mismo sistema de ondas y rebote.
- Se conserva monitor y fracción guardada. El personaje desplaza su aparición hacia dentro en las esquinas; se comprobaron los píxeles de la silueta en los tres bordes y ambos extremos.
- Pruebas: gravedad tras rotura, caducidad, umbral/rearme/espera, máscara del icono, material mate, contacto, límites de pantalla, apertura manual e invariancia de la posición. Secuencias sintéticas a 60 FPS con retirada normal y por contacto. No se forzó el consumo real de RAM para disparar el aviso.
- Comparación de dos ejecutables sobre el mismo equipo: el apartado Ajustes dio tiempos parecidos y la paleta varió según DPI y carga; esa ejecución no permite afirmar una mejora general de FPS. Los tiempos dependen de carga, escala y equipo; no garantizan una frecuencia concreta de escritorio. Pendiente la prueba manual prolongada del aviso en los dos monitores físicos.

## Filamentos, tipografía e idioma — 0.3.1

- Revisados 64 fotogramas consecutivos de formación/rotura de la referencia a 30 FPS nativos. Se sustituyen los dos segmentos rígidos por cuatro cadenas de siete puntos, con integración Verlet a 240 Hz, amortiguación, restricciones de longitud y rigidez de flexión. Grosor según estiramiento y geometría acotada; sin asignaciones por partícula ni crecimiento de malla.
- El selector ocupa 54 × 16 píxeles lógicos y elimina el texto exterior. Objetivo de pulsación más amplio que la superficie visible. Los textos usan un muelle canónico EN/ES separado del gesto del pulgar para evitar el salto al soltar un arrastre. Su desplazamiento conserva posición y mezcla al invertir el cambio. Las máscaras del idioma previo se guardan una sola vez por cambio.
- Segoe Print del sistema para nombres, ayudas y navegación; se conserva la fuente de lectura para cifras y texto pequeño. Máscaras rasterizadas al actualizar etiquetas, no por fotograma.
- Icono monocromo con ojos y silueta orgánica. Verificación de igualdad R/G/B en toda la imagen y contraste de ambos ojos; ocho resoluciones ICO.
- Pruebas de estabilidad de filamentos a 30/120 FPS, inversión del fundido, arrastre del selector y anchura de etiquetas en ambos idiomas. Secuencia de revisión de 240 fotogramas a 60 FPS. La revisión sintética no sustituye una prueba manual prolongada en los monitores físicos.

## Tinta física e icono — 0.3.0

- Selector reducido a EN / ES, mate y con desplazamiento continuo.
- Impulso proyectado a normal/tangente del borde y normalizado por escala. Energía limitada, 1–6 gotas balísticas con gravedad de pantalla y tensión hacia el borde; ola y muelle más intensos al lanzar con fuerza.
- Hilos dobles de tinta cerca del contorno y dos gotas pequeñas con recogida elástica. Tres gotas como máximo al arrastrar, con caducidad y distancia acotada. Al acabar el movimiento los efectos vuelven a reposo.
- La explosión conserva origen y destino: viaje visible de la cabeza de tinta con cola, sin salto directo al borde. La primera imagen del aterrizaje conserva el tamaño de la cabeza.
- Área de anclaje con reserva inferior de 72 píxeles lógicos por DPI, limitada en pantallas muy pequeñas. Se aplica al restaurar, soltar y aterrizar; los impactos dentro de la franja se aproximan al destino seguro antes de anclar.
- Icono vectorial asimétrico con nueva paleta porcelana/petróleo e ICO regenerado en ocho tamaños.
- Pruebas de dirección, intensidad, fin de partículas, reposo, trayectoria continua, franja de seguridad y compatibilidad de idioma. Capturas y secuencia de revisión creadas por el renderizador de producción. No se ha validado manualmente todo el recorrido en los dos monitores físicos ni se simula un fluido completo.

## Selector de idioma — 0.2.2

- Inglés por defecto; español opcional. Quinto campo en el archivo de ajustes, manteniendo intactos tema, tamaño, juegos y la marca de versión anterior. Las configuraciones sin idioma o con un valor inválido usan inglés.
- Selector integrado en el tamaño actual de Ajustes: dos opciones con deslizamiento, muelle interrumpible, deformación por velocidad y salida suave del hover. Permite pulsar o arrastrar; perder la captura devuelve el selector a la elección confirmada. El control no inicia el arrastre del fondo.
- Traducciones del HUD, Ajustes, paleta, tamaños, inicio, Rendimiento, bandeja y aviso de instancia existente. Textos recreados al cambiar el idioma; sin traducción, lectura de disco ni trabajo extra por fotograma.
- Pruebas de valor inicial/migración, conversión persistente, interacción, cancelación y conservación de otros ajustes. Revisión de ambas variantes mediante el renderizador real; pendiente comprobación manual prolongada.

## Panel compacto — 0.2.1

- Rendimiento pasa de 236 × 210 a 200 × 140, conservando tinta, muelles, parallax, navegación y arrastre. Porcentajes sin cajas blancas y tres líneas de memoria. Ajustes conserva su tamaño.
- Caché explícitamente incluida en lo disponible. Se mantiene el compromiso en el cálculo del aviso; el porcentaje ocupado por sí solo no recomienda limpiar. Los avisos breves distinguen compromiso alto, poca RAM, RAM ajustada y margen.
- Verificación: pruebas de navegación, bordes/esquinas a dos DPI y anchura del aviso más largo; revisión visual con cifras ilustrativas. Sin limpieza real ni prueba prolongada del sistema.

## Rendimiento y transición entre monitores en 0.2.0

- Nuevo apartado Rendimiento en el carrusel del HUD, con tarjeta de tinta, parallax y vuelta al HUD mediante cabecera/rueda. Los fondos conservan el gesto de arrastre.
- CPU con diferencias de GetSystemTimes; RAM física con GlobalMemoryStatusEx; compromiso con GetPerformanceInfo. Caché reutilizable como suma de las tres listas standby de PDH, no como suma a la memoria disponible ni como todo el sistema de caché activo.
- GPU por contadores GPU Engine: suma de procesos dentro de cada motor y máximo entre motores, sin sumar todos los motores como si fueran una sola carga. Contadores de idioma neutro. Datos no válidos o no disponibles se muestran como «—».
- Worker único, muestreo a 1 Hz únicamente dentro del apartado abierto y cancelación al cerrarlo/arrastrar. Consultas PDH y buffers se liberan al terminar; una consulta ya iniciada puede completar antes de cancelar. Textos se generan al cambiar la muestra, no por fotograma.
- Orientación conservadora por porcentaje disponible/compromiso. No hay nuevas limpiezas automáticas. La caché standby ya es reutilizable por Windows; no se promete que vaciarla mejore FPS.
- Eliminado el clamp inmediato de la posición del muelle al monitor del cursor. La gota mantiene posición, cola y velocidades globales; el tamaño del cuerpo sigue un muelle al cambiar DPI.
- Las uniones compartidas no aplastan el cuerpo ni hacen aterrizar los lanzamientos. Una ventana flotante finita puede cruzarlas; el plano de tinta usa distancia absoluta y banda local para evitar el rectángulo oscuro en el monitor vecino. La tinta anclada sigue recortada a su monitor/área útil.
- Superficie ampliada cuando es necesario por el nuevo DPI; al anclar se reconstruye para el destino. No se reinstala el estado ni se resetea la cola al cruzar.
- Cinco pruebas adicionales: cálculo CPU, agrupación GPU, consejo de RAM sin doble contabilización, trayectoria y bordes compartidos, navegación/fondo de Rendimiento. Se actualizó la prueba nativa: comprueba que la ventana flotante atraviesa la unión y sus esquinas permanecen transparentes, en vez de exigir que quede cortada por un solo monitor.
- Una prueba adicional con proveedores reales de Windows devolvió memoria física, compromiso, standby y porcentajes CPU/GPU válidos. La captura del nuevo panel usa datos de ejemplo para revisión visual.

Referencias: [memoria disponible en Windows](https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/ns-sysinfoapi-memorystatusex), [GetPerformanceInfo](https://learn.microsoft.com/en-us/windows/win32/api/psapi/ns-psapi-performance_information), [contadores por instancia](https://learn.microsoft.com/en-us/windows/win32/api/pdh/nf-pdh-pdhgetformattedcounterarrayw).

No se han probado todas las combinaciones físicas de monitores/DPI ni todos los controladores GPU. Las estadísticas y los consejos son orientativos; no se ha realizado una prueba prolongada ni se certifica esta compilación como producto comercial terminado.

## Arrastre e inicio en 0.1.5

- El gesto se decide al pulsar: permite cualquier fondo de HUD, Ajustes y paleta; excluye botones, sus textos, gotas seleccionables y el control de volver. La decisión se conserva durante la pulsación para no convertir un botón en arrastre al mover el cursor.
- La gota nace en la coordenada de agarre. La tarjeta y sus contenidos se contraen mientras emerge la bola; también avanzan los muelles de tamaño, tooltip, selector y peek durante el desprendimiento. El cuello termina con smoothstep y la cola conserva su posición y velocidad al separarse, evitando un estiramiento nuevo en el cambio de representación.
- Una limpieza pendiente conserva su indicador y resultado al reabrir después de mover la tinta.
- Se leyó la tarea real: apuntaba a la carpeta target/release, usaba sesión interactiva y permisos elevados, pero tenía restricciones de batería, StartWhenAvailable desactivado y límite PT72H. La comprobación se hizo sin modificarla.
- Inicio ahora usa una copia estable en %LOCALAPPDATA%/Gota/Gota.exe, tarea por usuario al iniciar sesión, Interactive/Highest, sin restricciones de batería, ejecución sin límite y StartWhenAvailable. Se comprueba la configuración registrada y se muestra error si falla. Las tareas desactivadas se reconocen como desactivadas; las activadas se actualizan al abrir la nueva versión.
- Se validaron sintaxis del script y creación de sus objetos nativos de Windows sin registrar ni ejecutar una tarea. Los objetos devolvieron Interactive, Highest, MSFT_TaskLogonTrigger, batería permitida, StartWhenAvailable verdadero y PT0S. La herramienta de revisión no tiene token de administrador, por lo que la reparación real queda para la propia aplicación elevada al abrirla.
- Tres pruebas adicionales cubren el agarre de fondos sin interceptar controles, conservación de la limpieza y detección de tareas desactivadas/XML en dos codificaciones, además de la visualización del error de inicio.

Referencias: [configuración de tareas de Windows](https://learn.microsoft.com/en-us/windows/win32/taskschd/taskschedulerschema-settings-tasktype-element) y [disparador de inicio de sesión](https://learn.microsoft.com/en-us/windows/win32/taskschd/taskschedulerschema-logontrigger-triggergroup-element).

## Ajustes de movimiento en 0.1.4

Se revisaron localmente ambos vídeos aportados; se priorizó la referencia de botones japoneses: compresión breve, icono separado de la cara y retorno elástico. Se conserva la física compartida del HUD y Ajustes.

- Atracción del cursor por gota mediante muelles existentes, giro derivado de velocidad y deformación local del contorno. Retorno con inercia al salir. Los centros dibujados y los objetivos de clic coinciden.
- Parallax algo más sensible y normalizado a la tarjeta completa. «‹ Ajustes», el nombre del color, iconos y gotas responden al movimiento; el texto se interpola en posiciones fraccionarias en lugar de redondearse a píxeles enteros.
- La corrección de cobertura de los glifos se precalcula al crear el texto. No se evalúa powf por píxel al moverlo.
- La gota elegida crece y se absorbe durante la expansión. No se dibuja marca de selección y, al terminar, su muestra desaparece. El color anterior vuelve a estar disponible.
- Se evita recalcular la distancia líquida completa en el interior opaco de la tinta. Una prueba compara los píxeles de la vía rápida con la referencia completa en las 16 paletas. El borde y el relleno de cada gota se componen en una sola pasada.
- El selector oculto no mantiene activa la animación. Se verifican también reposo y recuperación de la captura.

Medición release de 120 fotogramas, tamaño 150 %: Ajustes 3,36 ms a DPI 100 % y 11,96 ms a DPI 200 %; paleta con seguimiento por muelles 5,37 y 15,97 ms respectivamente. Son costes del renderizador en esta máquina, no una garantía de latencia/FPS ni una comparación controlada de toda la aplicación.

## Resultado actual

- Recorte de la ventana al monitor correspondiente durante anclaje, arrastre, vuelo y salpicaduras. La corrección anterior solo recortaba la fase anclada: el plano líquido del vuelo podía invadir el monitor contiguo. Ahora se comprueban también esos estados con ventanas Win32 reales sobre rectángulos de monitores apilados.
- Borde inferior deshabilitado. Se emplea el área útil para anclar sin ocupar la barra de tareas. Los aterrizajes usan la primera intersección de la trayectoria; se eliminó el imán de 90 px a las esquinas. La tinta en reposo conserva el punto exacto y se transforma al abrir para mantener los controles dentro.
- Persistencia inmediata después de aterrizar y al cerrar: borde, fracción precisa, punto interior de referencia e identificador del monitor. Carga compatible con posiciones anteriores; solo las del borde inferior se migran a un lateral. Escritura temporal, sincronización y sustitución con MoveFileExW para evitar truncar la configuración previa.
- 16 paletas. Selector con gotas asimétricas construidas con las mismas distancias y fusiones suaves de la tinta existente. Muelles de hover y pulsación compartidos con HUD/Ajustes, deformación y rotación derivada de su velocidad, entrada por filas. Sin el brillo especular ni el relieve coloreado del primer prototipo: comparte ink_color con el menú.
- Al pulsar un color, un frente líquido radial nace en la coordenada pulsada. Su arranque sigue la respuesta del muelle de la tarjeta; el contorno recibe un impulso acotado y rebota hasta asentarse. La cobertura del color es monótona para evitar que vuelvan a aparecer zonas del color anterior al rebotar. El frente se precalcula por columnas para evitar trigonometría y raíces por píxel. Los cambios sucesivos conservan las capas anteriores hasta completar su expansión.
- Seis tamaños mediante el botón habitual, sin selector separado. Buffers reservados según tamaño actual/destino con margen para el muelle; se liberan cachés sobredimensionadas al reconstruir. La escala visible se limita al espacio disponible.
- Mayor sensibilidad de descubrimiento: radio de 180 px lógicos con aparición progresiva y menos pronunciada desde lejos.
- Juegos: modo Permitir inicial y atajo Ctrl + Alt + G para abrir/cerrar manualmente. Eliminado el rechazo incondicional de pantalla completa y de un cursor confinado a un monitor. Se conservan políticas opcionales de retraso/ocultación. El atajo no reinicia ni oculta una limpieza en curso.
- HWND_TOPMOST reafirmado al presentar y cada 200 ms mientras la tinta es visible, sin robar foco. Bandeja con actualización/reintento, recuperación por TaskbarCreated, filtro UIPI para ese mensaje e icono alternativo si falla su carga pequeña.
- Entrada Windows encolada para evitar referencias mutables reentrantes durante callbacks. Liberación explícita de recursos GDI y mutex; cancelación de pulsaciones al perder captura. Inicio automático consultado/modificado fuera del hilo gráfico. Textos cacheados por tamaño entero de fuente.
- Se comprueba el estado real de las operaciones de limpieza antes de mostrar el porcentaje. Lectura defensiva de memoria/configuración y último fotograma de asentamiento de los muelles corregidos.

## Verificación

- 34 pruebas automáticas pasan: colisiones y destinos precisos; proximidad; visibilidad de controles según DPI; equivalencia de feedback HUD/Ajustes; retorno de botones; selección directa de colores; ciclo de seis tamaños; expansión radial e interrupciones; round trip y escritura atómica de posición; recorte nativo de capas ancladas, móviles y salpicaduras; raster paralelo/secuencial; reposo; recursos de icono y recuperación de bandeja; protección de una limpieza frente a atajos.
- Clippy pasa con todas las advertencias tratadas como errores y compilación release.
- Revisión visual de capturas del renderizador: paletas, esquinas, salida de hover y selector de gotas.
- En la revisión 0.1.2 pasó además una prueba contra Explorer real de registro, actualización, eliminación y recuperación del icono de bandeja. Se eliminó el icono temporal al terminar. Esa prueba no se ejecuta automáticamente en el aislamiento, donde no hay acceso al shell del escritorio.

## Límites

Las capturas y pruebas nativas reproducen geometría y renderizado, pero no sustituyen una sesión interactiva prolongada con los monitores físicos del usuario. Durante esta revisión no se han ejecutado limpiezas reales, alterado tareas de inicio ni sustituido el proceso abierto del usuario. La versión nueva reparará la tarea existente activada al ejecutarse con permisos de administrador. No se ha probado Fortnite directamente; una ventana Win32 no puede garantizarse visible sobre todos los modos exclusivos que evitan la composición del escritorio. No hay medición de RAM/CPU de una sesión prolongada. El renderizado a DPI alto todavía puede superar el presupuesto de 16,7 ms; los buffers acotados y trabajadores persistentes reducen asignaciones, pero no constituyen una garantía de 60 FPS en todas las escalas.
