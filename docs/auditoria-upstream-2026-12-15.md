# De Visual Pinball y PinMAME al jugador web

**Auditoría local del 15 de diciembre de 2026** · Jugador Rust/WASM de partida `7b106c5e72523b0d3190748caddc3418e788dfd2`.

**Decisión recomendada.** Mantener por ahora los scripts empaquetados. Corregir primero el lanzador y la salida 10 de F-14 con pruebas específicas. Incorporar la selección del perfil antes de cambiar la respuesta de todas las bolas. Para las mesas existentes, conservar el comportamiento que VPX asigna a 10.8.

### Avances posteriores a la auditoría

Las mediciones de las secciones siguientes corresponden a la revisión de partida. El commit `1ae0dec` corrigió el lanzador y la salida 10 de F-14. El jugador y las pruebas locales ahora leen `PHPR` de `GameStg/GameData`. El valor 1 selecciona 10.9. El valor 0, la ausencia del campo o un identificador desconocido seleccionan 10.8. El monitor de rendimiento muestra el perfil activo. La lectura complementaria es necesaria mientras `vpin` 0.27 descarte esa etiqueta.

La primera etapa cubre masa de bolas creadas desde VBScript, apoyos, fricción, rebotes y contactos entre bolas. Se puede repetir con `cargo test -p vpw-physics --test profiles` y `cargo test -p vpw-table --lib profile::tests`. Queda pendiente comparar las geometrías y los flippers de 10.9 con VPX nativo.

Dos decisiones de compatibilidad afectan al perfil 10.8 del port.

* Las sacudidas afectan la velocidad de la bola. Solo 10.9 incorpora además la aceleración proyectada en el cálculo de apoyo. Aplicarla en 10.8 alteró la secuencia del rotor de Circus.
* Si la varilla alcanza a la bola tras un intervalo positivo sin transferir otro impulso, 10.8 conserva ese instante para limitar el recorrido. Así se recuperan `lock1_hit` y `lock1_unhit` en LOTR. Ambos perfiles descartan impactos sin efecto de tiempo cero y conservan los contactos de apoyo.

Las 14 mesas del lote eligieron 10.8. Con los scripts empaquetados coincidieron los eventos de piezas, interruptores, bobinas, lámparas y puntos de control con la referencia previa. Cinco ejecutaron firmware real. El ensayo corto de `t2_l8` volvió a insertar una bola de prueba. En una partida independiente en Edge, la ROM sirvió las tres bolas sin ayuda y terminó con 3.174.170 puntos según la RAM de la placa WPC.

Para verificar la selección de 10.9 en Edge se usó una copia temporal de F-14 con `PHPR=1`. Tanto la original como la copia aceptaron crédito, iniciaron la partida con `f14_l1` y superaron la prueba de lanzamiento. Todavía falta validar una mesa diseñada específicamente para 10.9.

### Segunda etapa de física · Flippers

El motor ahora subdivide el paso cuando el flipper llega a un tope, fija el ángulo exacto y devuelve el 30 % del momento angular en sentido contrario por encima del umbral de VPX. El perfil 10.8 conserva la inercia de una varilla. El 10.9 calcula la de la figura delimitada por las dos circunferencias y sus tangentes. Para radios 21,5 y 13 y longitud 130, la relación entre ambas inercias es 0,89736. La propiedad `Mass` de VBScript usa el modelo activo.

En 10.9 el giro de la bola ya no le quita apoyo a la cara del flipper. El cálculo incluye la aceleración de la cara en movimiento y el par que puede resistir la bobina en el tope. En ambos perfiles se considera la sacudida del gabinete al calcular el contacto con el flipper. La geometría de la punta sigue teniendo la limitación de VPX para contactos en reposo.

Las pruebas de `cargo test -p vpw-physics --test flipper_profiles` cubren la inercia, el impulso y retroceso, la fricción estática y dinámica, el apoyo y la llegada a cero en ambos sentidos. La referencia fue el código y los casos de prueba de VPX, sin ejecutar el binario nativo.

#### Cómo interpretar la cobertura posterior al cambio de flippers

Con los nuevos topes, el recorrido original de 12 segundos y el primer barrido de piezas dejaron de cubrir 12 eventos de LOTR y `sw41_unhit` en Circus. La prueba conserva ese recorrido y añade tiros en cuatro direcciones para sensores sin entrada o salida observada. El informe registra su cantidad en `trigger_retries` y los eventos que aparecieron solo durante esa etapa en `retry_handlers`. Para comparar la cobertura del ensayo anterior hay que restar esos eventos de `completed_part_handlers`.

En los tiros adicionales, el ensayo sigue la bola hasta que sale del sensor o cumple 240 ms. Si a los 120 ms un kicker retiene esa misma bola de prueba dentro del sensor, el ensayo la expulsa por la ruta física del kicker. `probe_release_items` contiene los índices de los sensores que necesitaron esa intervención. En esta corrida sucedió únicamente con `sw19` de LOTR. Se verificó la salida del sensor, pero queda pendiente verificar la liberación autónoma del bloqueo por la ROM.

En las cinco mesas con ROM, el conjunto de manejadores de piezas ejecutados, contado por mesa, pasó de 268 a 357 incluyendo los tiros adicionales. La prueba en Edge verificó el lanzamiento de F-14 en ambos perfiles. En la partida de Terminator 2 con `t2_l8` la placa sirvió tres bolas y registró 1.294.740 puntos al terminar.

### Tercera etapa de física · Rampas y paredes laterales

Se comparó el port con el código de VPX `ccd2a43a` y se reprodujeron sus casos de prueba en Rust. No se ejecutó el binario nativo de VPX para comparar trayectorias cuadro a cuadro.

* [Ramp::PhysicSetup y AddWallQuad](https://github.com/vpinball/vpinball/blob/ccd2a43ac65f409d777fcd34e94ba3f7e902dec4/src/parts/ramp.cpp#L399-L765) conservan las paredes escalonadas en 10.8. En el caso de regresión #222 la bola que circula arriba puede escapar y la de abajo puede chocar contra una pared invisible. El perfil 10.9 usa paneles que siguen la pendiente, con colisión por ambas caras y juntas en los bordes expuestos y los cambios de dirección. En ese caso contiene la bola superior y deja pasar la inferior.
* En ambos perfiles se incorporó la cara inferior del piso de la rampa y se corrigieron las uniones entre triángulos. El vidrio ahora usa las alturas de ambos extremos y los laterales del gabinete cierran hasta ese plano, como en [PhysicsEngine.cpp](https://github.com/vpinball/vpinball/blob/ccd2a43ac65f409d777fcd34e94ba3f7e902dec4/src/physics/PhysicsEngine.cpp#L262-L328).
* En Circus, un tiro artificial a corta distancia podía alcanzar un blanco antes de que `CoR.Update` registrara el nuevo identificador de bola. El ensayo mantiene cada bola de prueba fuera del gabinete durante un intervalo de `GameTimer` antes del tiro. El script de la mesa y la ROM siguen intactos.

Las nueve pruebas de geometría se ejecutan con `cargo test -p vpw-table --test ramp_profiles`. Para la prueba dirigida de South Park hay que indicar en `VPW_SOUTH_PARK_TABLE` la ruta absoluta de Bigus MOD 3.0 y en `VPW_ROM_DIR` la carpeta con `sprk_103.zip`. Con `cargo test -p vpw-game --test whitestar south_park_super_vuk -- --nocapture` el ensayo alimenta el expulsor mediante `SuperVUKAddBall`. En los dos perfiles se registró el pulso de la bobina 3 de la ROM y se siguió la misma bola hasta una altura de 170 unidades, por la rampa de alambre y de vuelta al tablero.

El ejecutor nativo permite repetir el lote con `python -B tools/table_corpus.py <carpeta-de-mesas> --roms <carpeta-de-roms> --seconds 12 --release --physics-profile 10.9 --report target/ramp-final109.json`. Al omitir `--physics-profile` se respeta el perfil del archivo. El informe distingue `file_physics_profile` de `physics_profile`. La opción no cambia el VPX ni permite forzar el perfil del navegador.

Las 14 mesas pasaron tanto con su perfil de archivo (10.8 en todas) como con 10.9 forzado. Se verificaron los mismos hashes de mesas y ROM. El ensayo apuntó a 125 rampas con colisión, 103 de ellas en las cinco mesas con firmware activo. Apuntar a una rampa no acredita que la bola haya completado su recorrido.

| Mesa y ROM | Rampas con colisión | Manejadores de piezas en 10.8 | En 10.9 |
|---|---:|---:|---:|
| F-14 Tomcat · `f14_l1` | 16 | 61 | 61 |
| Lord of the Rings · `lotr` | 36 | 85 | 87 |
| South Park · `sprk_103` | 14 | 75 | 75 |
| Terminator 2 · `t2_l8` | 28 | 64 | 62 |
| Circus · `circus7` | 9 | 72 | 74 |

Con 10.8 se mantuvieron los 357 manejadores de la referencia previa y los puntos de control de partida. Cambiaron algunas salidas durante los tiros. En 10.9 los tiros dejaron de activar `trigger3_hit` en F-14, `sw30_hit` y `sw41a_hit` en LOTR y los dos eventos del slingshot izquierdo en T2. Activaron otros siete eventos. Queda por verificar la cobertura con tiros específicos. Las formas de colisión de las 103 rampas pasaron de 9.687 a 11.127 en 10.8 y 13.943 en 10.9. Falta medir el coste en el teléfono.

En ambos lotes cortos se asistió la salida de la bola de prueba en `sw19` de LOTR y se insertó una bola de prueba en T2. En Edge, por separado, F-14 superó el lanzamiento con el archivo original y una copia temporal con `PHPR=1`. En T2 la ROM sirvió las tres bolas sin ayuda y terminó la partida con 1.284.030 puntos.

### Cuarta etapa de física · Eventos y partidas aceleradas

Se cotejaron los fuentes de Visual Pinball `ccd2a43a` y PinMAME `a979b50b` con el port. El ensayo ejecuta el jugador Rust y sus placas emuladas. No compara dos binarios en paralelo.

* [TriggerLineSeg](https://github.com/vpinball/vpinball/blob/ccd2a43ac65f409d777fcd34e94ba3f7e902dec4/src/physics/collideex.cpp#L1906-L1914) usa la [tolerancia vertical de LineSeg](https://github.com/vpinball/vpinball/blob/ccd2a43ac65f409d777fcd34e94ba3f7e902dec4/src/physics/collide.cpp#L169-L174). Ahora un sensor poligonal admite medio radio de la bola a cada lado de su intervalo vertical. En F-14, la bola sobre la rampa cruza `Trigger3` con el centro a 84,11 unidades. El borde superior está a 76,11. El manejador reproduce un sonido sin cambiar interruptores.
* En LOTR se apuntó a la circunferencia efectiva de los [capturadores](https://github.com/vpinball/vpinball/blob/ccd2a43ac65f409d777fcd34e94ba3f7e902dec4/src/parts/kicker.cpp#L94-L119). Para los [slingshots](https://github.com/vpinball/vpinball/blob/ccd2a43ac65f409d777fcd34e94ba3f7e902dec4/src/physics/collideex.cpp#L59-L107) el tiro va al centro del segmento activo, en sentido contrario a su normal y por encima del umbral. El ejecutor usa una segunda instancia de la placa para evitar que los tiros del barrido dejen ocupado un interruptor compartido. El informe exige el evento y el cierre esperado durante el mismo tiro.
* `core.vbs` genera manejadores con `CreateEvents` y `ExecuteGlobal` durante la inicialización. Se repite el registro de colisiones una vez después de los `_Init`. Los dos capturadores de T2 vuelven a comunicar las entradas a la ROM. Una prueba sin archivos externos verifica tanto el inicializador de la mesa como el de una pieza.
* Para el mecanismo móvil de T2 se implementaron [Mech y GetMech](https://github.com/vpinball/pinmame/blob/a979b50bba88f04df97d0d314cb398347d61080a/src/wpc/vpintf.c#L355-L379) con el [movimiento de PinMAME](https://github.com/vpinball/pinmame/blob/a979b50bba88f04df97d0d314cb398347d61080a/src/wpc/mech.c#L152-L197). El soporte se limita al modo lineal de ida y vuelta con una bobina, velocidad predeterminada, frecuencia de 60 Hz e interruptores por intervalo de pasos. La mesa configura la bobina 11 y los sensores 32 y 33.

El ejecutor [autoplay.py](../tools/autoplay.py) usa controles normales, sin insertar ni liberar bolas por la fuerza. Cada semilla tiene un proceso independiente y una memoria de placa nueva. Solo `t2_l8` tiene una comprobación de final de partida basada en RAM. Las demás ROM se clasifican como `unverified`. El muestreo de interruptores del simulador es de 20 ms y puede omitir pulsos breves. Las pruebas dirigidas muestrean cada milisegundo.

En T2 Bigus MOD 3.0 con `t2_l8` se usaron las semillas 1 a 100 y el perfil 10.9, con un límite de 240 segundos simulados. Las tres corridas usaron los mismos archivos de mesa y ROM.

| Versión del ensayo | Partidas completas | Alcanzaron el límite |
|---|---:|---:|
| Antes de registrar los eventos generados en los inicializadores | 71 | 29 |
| Con los eventos de los capturadores | 98 | 2 |
| Con los eventos y el mecanismo móvil | 100 | 0 |

En la última corrida se verificaron 300 bolas, 100 puntajes distintos y el final de partida indicado por la ROM. Las semillas 34 y 97 alcanzaron `GunLock0_Hit` y cada una registró cuatro cierres del sensor 32. Con cuatro procesos, 8.308,22 segundos simulados se ejecutaron en 96 segundos reales. Es una medida de rendimiento agregado en esta computadora que excluye la compilación. Las semillas 3, 4, 34 y 97 también terminaron con el perfil original 10.8.

El lote de 14 mesas pasó en ambos perfiles sin perder manejadores frente a su referencia. Las cinco mesas con ROM ejecutaron 364 manejadores en 10.8 y 367 en 10.9, contados por mesa. Además de los cinco eventos pendientes, se verificaron el drenaje de T2 (interruptor 18) y las entradas de sus dos capturadores (51 y 55). En LOTR, la prueba de salida de `sw19` aún requirió la expulsión asistida de la bola artificial. Esa asistencia solo existe en el barrido de piezas.

## 1. Qué se actualizó

| Repositorio hermano | Revisión anterior | Revisión local actual | Diferencia de historial |
|---|---|---|---:|
| [Visual Pinball](https://github.com/vpinball/vpinball/compare/63f31bdd9732758e45b9d1b3a44c392c49da78cf...ccd2a43ac65f409d777fcd34e94ba3f7e902dec4) | `63f31bdd` · 22 ago. | `ccd2a43a` · 14 dic. | 1.893 commits |
| [PinMAME](https://github.com/vpinball/pinmame/compare/38d4b30b6b72e349b766c4af5c24926fd63dc2bc...a979b50bba88f04df97d0d314cb398347d61080a) | `38d4b30` · 21 ago. | `a979b50` · 14 dic. | 885 commits |

Ambos clones estaban limpios. Se verificó la ascendencia y se avanzó `master` por fast-forward hasta `origin/master`. Los recuentos incluyen fusiones. VPinMAME está en [src/win32com](https://github.com/vpinball/pinmame/tree/a979b50bba88f04df97d0d314cb398347d61080a/src/win32com). Se actualizaron también los fuentes de libpinmame, procesadores, sonido y los complementos incluidos en los dos árboles. El navegador ejecuta las implementaciones Rust. Actualizar estos clones no sustituye el emulador del jugador.

El alcance fue código fuente y validación local. No se recompilaron ni instalaron los dos originales, ni se actualizaron las dependencias de Cargo, los binarios externos o el sitio publicado. Las pruebas comparan el mismo jugador con distintas bibliotecas VBS y casos físicos concretos con fórmulas y pruebas de VPX. Queda pendiente una comparación cuadro a cuadro con los dos binarios nativos de diciembre.

## 2. Terminator 2 demuestra por qué importa probar la partida

En Edge con Playwright, la misma mesa, ROM `t2_l8` y WASM local, cada ejecución con almacenamiento de navegador nuevo.

| Biblioteca | Resultado |
|---|---|
| 70 scripts empaquetados, carga normal | Un jugador, bolas 1, 2 y 3, fin de partida con 1.245.700 puntos. |
| 74 scripts de `ccd2a43a`, sin modificar | Acepta créditos. Sigue en fin de partida con cero jugadores. Venció la espera de 60 segundos para Start. Se reprodujo en dos ejecuciones. |
| Los mismos 74, añadiendo únicamente `IsEmpty(swStartButton) Or` en WPC.vbs | Partida completa. En la repetición que conserva las mayúsculas originales de todos los archivos, 1.271.960 puntos. |

La puntuación varía con los tiempos de entrada. Los criterios son jugador activo, tres bolas servidas, fin de partida y puntuación positiva leídos desde la memoria WPC y la escena. El test pulsa el lanzador, no recorre todos los modos.

**Causa aislada en la integración web.** [WPC.vbs original](https://github.com/vpinball/vpinball/blob/ccd2a43ac65f409d777fcd34e94ba3f7e902dec4/src/scripts/WPC.vbs#L51-L56) decide el valor por defecto mediante la comparación con 13 y `Err`. En esta combinación de mesa e intérprete, la variable vacía deja Start sin el valor 13. [La copia web](../web/src/scripts/wpc.vbs#L51-L55) trata explícitamente `Empty`. La matriz acumulada pasó de `0020f73a04a3dc01` a `0020f73a04a3cc01`. La diferencia `0x1000` corresponde al interruptor 13 según [switch_matrix](../crates/vpw-game/src/controller.rs#L872-L880). La prueba de una línea separa ese efecto de los otros cambios. No demuestra que VPX nativo falle. Conviene comparar la semántica de variable ausente, `Empty`, `Err` y `On Error Resume Next` antes de quitar la adaptación. Conservar también las defensas de puerta y tilt hasta probarlas por separado.

**Cómo se escapaba.** [El sondeo](../crates/vpw-game/examples/corpus_probe.rs#L370-L429) pulsa moneda a los 2 s, Start a los 4 s y si la escena sigue vacía intenta crear una bola a los 6 s. Esa ayuda permite probar piezas. En ambas variantes había cero bolas en el control posterior a Start y una tras el lanzamiento. La actividad de la ROM y el movimiento posterior podían dar un resultado verde aun sin jugador. Ahora se registran los interruptores que se cierran durante los 60 ms de Start y si se usó esa ayuda. [El contrato para el SHA-256 exacto de T2](../tools/table_expectations.json) exige el 13 en esa ventana. La prueba de [partida en navegador](../web/tests/rom-game.spec.ts) sigue siendo necesaria para saber si la ROM aceptó Start.

## 3. Física, por componente

[VPX guarda PHPR](https://github.com/vpinball/vpinball/blob/ccd2a43ac65f409d777fcd34e94ba3f7e902dec4/src/parts/pintable.cpp#L3887-L3891) y usa 10.8 si falta o es inválido. [Las constantes y el desglose por perfil](https://github.com/vpinball/vpinball/blob/ccd2a43ac65f409d777fcd34e94ba3f7e902dec4/src/physics/physconst.h#L78-L166) distinguen compatibilidad y cambios de modelo. El port conserva el paso de 1 ms, la escala temporal de 10 ms, gravedad 1,81751 y umbral de contacto 0,099. En la ruta de carga revisada de `vpin 0.27.0` y en el motor Rust no encontré selección de perfil. Tampoco se debe equiparar el port a todo el 10.8 actual, que recibió arreglos compartidos.

### Casos medidos en Rust

Sonda local de las funciones públicas, con gravedad en −Z y sin giro ni sacudida. Los números de VPX son los que dan sus ecuaciones en esas condiciones, redondeados. Se aplicó el contacto individual, sin sumar después un paso completo de simulación.

| Caso | Rust observado | VPX 10.8 | VPX 10.9 |
|---|---|---|---|
| Contacto plano, masa 1, Δv normal | 0,181751 | 0,181751 | 0,181751 |
| Mismo contacto, masa 4 | 0,727004 | 0,727004 | 0,181751 |
| Aceleración superficial vertical, masa 4 | −0,4543775 | −0,4543775 | −1,81751 |
| Dos bolas iguales, velocidades iniciales 0,20 y 0, sin penetración | 0,02 y 0,18 | 0,10 y 0,10 | 0,10 y 0,10 |
| Mismo choque, velocidades 1 y 0 | 0,10 y 0,90 | 0,10 y 0,90 | 0,05 y 0,95 |

- **Contacto y masa.** [collision.rs](../crates/vpw-physics/src/collision.rs#L197-L228) multiplica la reacción por la masa y divide la gravedad superficial por ella. [VPX](https://github.com/vpinball/vpinball/blob/ccd2a43ac65f409d777fcd34e94ba3f7e902dec4/src/physics/hitball.cpp#L378-L393) independiza ambas magnitudes en 10.9. Hay [pruebas nativas](https://github.com/vpinball/vpinball/blob/ccd2a43ac65f409d777fcd34e94ba3f7e902dec4/tests/physics/test-physics-defects.cpp#L100-L140) para trasladar. Además, [CreateSizedBallWithMass](../crates/vpw-game/src/items.rs#L1260-L1278) aplica el radio e ignora la masa inicial, aunque el objeto bola admite escribirla después. VPX la pasa al crear la bola. Probar ambas vías.
- **Multibola.** [collide_balls](../crates/vpw-physics/src/ball.rs#L383-L426) usa masas inversas y trata una bola bloqueada como inmóvil. Aplica restitución 0,8 a los dos impactos medidos. [VPX](https://github.com/vpinball/vpinball/blob/ccd2a43ac65f409d777fcd34e94ba3f7e902dec4/src/physics/hitball.cpp#L240-L304) suprime el rebote a baja velocidad en ambos perfiles y usa 0,9 en impactos rápidos de 10.9. Probar pilas de tres bolas, contactos en reposo, disparo único de eventos y gravedad elevada.
- **Lanzador, prioridad alta.** Se reprodujo el caso de [389a3714](https://github.com/vpinball/vpinball/commit/389a3714104544a9188facf3e990703b2d4f7dff). Punta en Y=1960 con velocidad −10, bola centrada de radio 25 en Y=1935 con velocidad −5, transferencia 1. [hit_test](../crates/vpw-physics/src/plunger.rs#L440-L484) devuelve tiempo cero para masas 1 y 4. Con masa 1 la velocidad final es −12,004112. Con masa 4 el impulso equivale a −2,5 y [collide](../crates/vpw-physics/src/plunger.rs#L508-L521) retorna dejando −5. El original descarta ese segundo candidato antes de elegir el impacto. Se verificó el choque sin efecto. Que una bola atraviese el tablero en una mesa del lote sigue sin demostrarse.

### Revisión estática y pruebas que faltan

| Parte | Resultado de la comparación | Prueba de aceptación propuesta |
|---|---|---|
| Reloj, matemáticas e índice espacial | [vpw-physics](../crates/vpw-physics/src/lib.rs) usa paso fijo con recuperación acotada, vectores de `vpw-math` y [quadtree](../crates/vpw-physics/src/quadtree.rs). El orden determinista de candidatos, contactos y pares de bolas puede cambiar empates respecto del C++. | Repetir las mismas entradas a 30, 60 y 120 Hz. Comparar tiempos de impacto y estados por milisegundo y aislar pausas que superen el límite de recuperación. |
| Flippers | VPX subdivide por llegada al tope con [GetHitTime](https://github.com/vpinball/vpinball/blob/ccd2a43ac65f409d777fcd34e94ba3f7e902dec4/src/physics/PhysicsEngine.cpp#L650) y corrigió [el tope a 0°](https://github.com/vpinball/vpinball/commit/05535c2d434e783c028af20620a6ea0e89460124). [Rust limita el ángulo](../crates/vpw-physics/src/flipper.rs#L418-L432) al avanzar. No encontré la misma subdivisión. | Probar ambos sentidos, bola atrapada y llegada exacta a cero. El bloqueo del original no quedó reproducido en Rust. |
| Sacudida y fricción | [4de1c26b](https://github.com/vpinball/vpinball/commit/4de1c26b8a019d8c74e8a641ea7ae295315eb504) suma la aceleración del marco al calcular contacto. Rust tiene nudge, pero el contacto revisado usa gravedad. 10.9 también cambia el límite de fricción al rebotar contra paredes. | Reposo, deslizamiento y giro con la misma secuencia de sacudidas. Distinguir el cambio común del específico de perfil. |
| Paredes y cristal | [El gabinete Rust](../crates/vpw-table/src/physics.rs#L190-L204) usa altura superior en un lateral e inferior en el otro. [4529d3ea](https://github.com/vpinball/vpinball/commit/4529d3ea401697e7ab54cf6ff8f8a90f5c97f2d0) completa ambos laterales con la misma base y una cuña triangular cuando el cristal está inclinado. | Lanzamiento alto junto a ambos laterales invirtiendo la pendiente. |
| Rampas, gomas, primitivas y superficies | Se construyen colisionadores específicos. [fa387acd](https://github.com/vpinball/vpinball/commit/fa387acd8632c2547aad83a570d08be59fffff2e) corrige huecos de paredes en rampas pronunciadas de 10.9. La conversión de [mallas físicas](../crates/vpw-table/src/physics.rs#L1447) tampoco reproduce toda la reducción progresiva. | Recorrer las uniones con dos radios y comparar normales y número de caras, además de la imagen. |
| Kickers, triggers, gates y spinners | [a2150530](https://github.com/vpinball/vpinball/commit/a215053078b52475e85be541464c9b96ea13c15a) trata altura de captura, entradas y salidas, tolerancias y radios en 10.9. [911ad054](https://github.com/vpinball/vpinball/commit/911ad0543b67b82cfe1f76a5b91b9c66726be79d) revisa el movimiento en contacto. Son puntos de comparación pendientes en [parts](../crates/vpw-physics/src/parts.rs) y [trigger](../crates/vpw-physics/src/trigger.rs). | Captura elevada, teletransporte, cruce en ambos sentidos, permanencia junto al borde e inercia tras el contacto. Contar Hit y UnHit. |
| Bumpers, dianas y slingshots | Hay geometría, eventos y animación de dianas. El lote ejecuta manejadores reales de estas familias. `SlingshotThreshold` figura entre las propiedades sin efecto en LOTR. | Comparar umbral, impulso, sonido, tiempo hasta Dropped y restitución tras el reset. |

## 4. Del archivo al jugador

| Subsistema | Qué traduce el port | Diferencia relevante |
|---|---|---|
| Lectura y empaquetado | `vpin`, [vpw-table](../crates/vpw-table/src) y [la importación web](../web/src/lib/ingest.ts) cubren la ruta VPX y ZIP. | Los cuatro ejemplos de `src/assets` son ahora directorios VPZ. [Pages](../.github/workflows/pages.yml#L69-L82) fija la revisión de agosto y busca `*.vpx`. Adelantar ese SHA sin preparar la conversión dejaría esa selección vacía. Mantener ejemplos antiguos y agregar VPZ por separado. |
| VBScript | Intérprete Rust con parser, objetos y eventos. Se analizaron los 70 archivos incluidos y los 74 nuevos. | Tras normalizar nombres y saltos CRLF, 69 de los 70 incluidos coinciden con agosto. Solo WPC difiere. Frente a diciembre coinciden 4, cambian 66 y se añaden `p2k`, `pinheck`, `spike1` y `tecnoplay`. Hay cambios de comentarios. Parsear un script tampoco acredita su ejecución. |
| Reloj de scripts y ROM | [Game::step](../crates/vpw-game/src/lib.rs#L801-L845) avanza física y placa, mezcla audio, despacha eventos, actualiza dianas y ejecuta timers. [El jugador](../crates/vpw-player/src/lib.rs#L440-L465) sincroniza al completar la tanda de física. | [PhysicsEngine.cpp](https://github.com/vpinball/vpinball/blob/ccd2a43ac65f409d777fcd34e94ba3f7e902dec4/src/physics/PhysicsEngine.cpp#L536-L582) invoca timers especiales −2 y 0 dentro de su secuencia. Comparar el orden exacto de Hit, escritura del interruptor, pulso de bobina y timer cuando coinciden en un cuadro. |
| Objetos y materiales | El script puede leer el valor que acaba de asignar. [remember](../crates/vpw-game/src/items.rs#L623-L645) también conserva propiedades todavía sin efecto de motor. | Priorizar `Intensity`, `BlendDisableLighting` y `FadeSpeedUp` por frecuencia y validar imágenes. `IntensityScale` tiene su propio tratamiento. |
| Renderizado | [vpw-render](../crates/vpw-render/src) usa WebGPU/WGSL, iluminación precalculada, partes dinámicas, [reflejos planares con caché](../crates/vpw-render/src/reflection.rs), posprocesado y [adjuntos transitorios](../crates/vpw-render/src/pipeline.rs#L773) cuando están disponibles. | Es una implementación específica de la web. Las mejoras a BGFX no se trasladan automáticamente. Revisar [profundidad de fondos](https://github.com/vpinball/vpinball/commit/d33ef9e7eba317acee97ac3c79809e94877dea03) y [pantallas secundarias retenidas](https://github.com/vpinball/vpinball/commit/b64af40c8e0336642b910f0b9e81b756a39580e5) con capturas fijas. No se midieron FPS en el Samsung. |
| Entrada, guardado y presentación | [Entrada web](../web/src/lib/input.ts), controles, trabajadores, biblioteca local y audio adaptan el juego al navegador. T2 verifica teclado, pausa, monitor y lectura de RAM. | Quedan por comparar latencias táctiles, plunger físico, gabinete, periféricos, B2S y pantallas externas. Editor, COM de Windows, VR y configuración de hardware quedan fuera de la equivalencia demostrada. |

## 5. PinMAME, VPinMAME y sonido

1. **F-14, corrección clara de cableado.** [673d19e](https://github.com/vpinball/pinmame/commit/673d19ededdd08ffbe541d79d21acde08726dcb2) clasifica la salida 10 como bobina de expulsión centro-izquierda y deja la 11 como iluminación general. [Rust](../crates/vpw-s11/src/games.rs#L100-L109) registra ambas como luces. La mesa local asigna `SolCallback(10)` a `bsLC.SolOut` y 14 a `PFGI`. El multiplexor 14 ya coincide. [El controlador](../crates/vpw-game/src/controller.rs#L720-L722) instala la clasificación, aunque [did_fire](../crates/vpw-s11/src/io.rs#L598-L613) usa pulsos acumulados. Se confirmó el dato erróneo. Falta demostrar que se pierda una expulsión concreta. Probar captura, pulso corto, expulsión única y estabilidad de la 11.
2. **Gottlieb System 80.** [9787d54](https://github.com/vpinball/pinmame/commit/9787d5428fe193f9e96abc2d0641904ae9a810c8) distingue 80/80A de 80B y expone tilt también a GI. [io.rs](../crates/vpw-gts80/src/io.rs#L221-L231) usa una fórmula para todas. Con ambos relés activos, los bits de salida 10 y 11 corresponden a 2 en Rust y en 80/80A, y a 3 en el 80B actualizado. Falta comprobar las cuatro combinaciones por familia. Circus por sí sola no valida 80B.
3. **WPC.** El manifiesto tiene 468 nombres. [La selección de placa](../crates/vpw-game/src/controller.rs#L493-L557) permite explícitamente `t2_l8` y rechaza los otros WPC del listado. T2 usa ROM de 512 KiB, NVRAM de 8 KiB, cinco segundos de inicialización si es nueva, interruptor 32 normalmente cerrado y matriz de flippers 12/11. Las pruebas aisladas arrancaron 19 de 19 ROM disponibles con actividad de pantalla. Eso no equivale a 19 mesas web jugables.
4. **Sonido WPC.** [La ruta WPC](../crates/vpw-game/src/controller.rs#L203-L222) devuelve audio de placa vacío. Los efectos del VPX pueden producir señal y hacer pasar la medición de audio. [29e1392](https://github.com/vpinball/pinmame/commit/29e1392348bd79bf061adde54e54c07ff837c965) implementa respuestas de placas WPC y DCS incluso con sonido desactivado. Comparar comandos y acuses de recibo antes de extender WPC a más juegos.
5. **System 11, Data East y Whitestar.** El catálogo local de S11 tiene 293 nombres distintos, con configuración por máquina y detección parcial. Una ROM de S11 pasó la prueba de arranque disponible. [Whitestar](../crates/vpw-ws/src/games.rs) combina registros y detección por estructura del ZIP. LOTR y South Park permiten probar dos cadenas de sonido. El ARM de audio `vpw-at91` tampoco implica soporte de la placa de juego SAM. Los scripts nuevos por sí solos no habilitan Spike o Pinball 2000.
6. **CPU y periféricos.** `vpw-bus`, 6502, 6800, 6809, ARM7, PIA 6821 y RIOT forman implementaciones propias. En [ARM7](../crates/vpw-arm7/src/arm.rs#L538) ya se rota la palabra en lecturas desalineadas, cambio de interés de [547cddd](https://github.com/vpinball/pinmame/commit/547cddd4c43cd1997dd3cd4dffe48af4e6c1299b). Para validar equivalencia faltan trazas de instrucciones, interrupciones, registros y ciclos a iguales entradas. Los arranques de firmware comprueban rutas reales, sin cubrir todos los opcodes.
7. **BSMT2000.** [2150eab](https://github.com/vpinball/pinmame/commit/2150eab0ce9392b999960dbd008b523dc2178f1e) conserva la fracción de posición, revisa bucles, ADPCM y la modulación del registro 0x77. [El chip Rust](../crates/vpw-audio/src/bsmt2000.rs#L219-L244) todavía borra la fracción al escribir la posición. Comparar PCM de bucles cortos y reinicio con una traza idéntica de registros. El volumen máximo no mide afinación ni continuidad.
8. **Interfaz VPinMAME.** Conté 77 nombres únicos de métodos y propiedades en [IController](https://github.com/vpinball/pinmame/blob/a979b50bba88f04df97d0d314cb398347d61080a/src/win32com/VPinMAME.idl#L159) tras excluir comentarios y duplicados de lectura/escritura. [El adaptador Rust](../crates/vpw-game/src/controller.rs#L1216-L1305) reconoce explícitamente 13 de esos nombres. Incluye `GameName`, `Run`, `Running`, `Switch`, `Lamp`, `Solenoid`, `ChangedLamps`, `ChangedSolenoids`, `ChangedGIStrings`, `ChangedLEDs`, además de `Stop` vacío, `Pause` fijo y `Version` constante. Solo GameName y Switch tienen escritura específica. Otros accesos pueden terminar en un objeto genérico. Priorizar `Lamps` ([41b4a9a](https://github.com/vpinball/pinmame/commit/41b4a9af64d28ffd1a020a1c893e553ac7a65731)), mecanismos, máscaras y DIPs según uso real. El recuento incluye opciones específicas de Windows y no es un porcentaje de jugabilidad.

## 6. Resultados por mesa

Antes de exigir el cierre de Start, las dos bibliotecas pasaban 14 de 14 casos. Con el nuevo control, misma selección de archivos por huella, compilación release, 12 segundos de juego simulado por caso y disparos dirigidos posteriores.

| Variante | Lote | Start de T2 durante la pulsación | Partida web de T2 |
|---|---:|---|---|
| Scripts incluidos | 14/14 | 13 | Completa |
| Scripts de diciembre intactos | 13/14 | Falta 13 | No se incorpora el jugador |
| Diciembre con la comprobación de variable vacía para Start | 14/14 | 13 | Completa |

Las otras nueve entradas del lote son ejemplos y escenarios de calibración sin ROM. Incluyen cuatro VPX de ejemplo y la prueba de elasticidad recuperados de la revisión anterior para mantener el conjunto estable. No se usaron las versiones VPZ como sustitutos. Las cinco mesas con ROM dieron los siguientes resultados con la biblioteca web.

| Mesa · ROM | Objetos vinculados / origen | Piezas con tiro intentado | Manejadores observados / sin observar | Propiedades sin modelar | Start observado |
|---|---:|---:|---:|---:|---:|
| F-14 · `f14_l1` | 741/741 | 156 | 45 / 20 | 3 | 3 |
| Lord of the Rings · `lotr` | 697/697 | 287 | 51 / 27 | 17 | 54 |
| South Park · `sprk_103` | 582/582 | 175 | 59 / 30 | 6 | 54 |
| Terminator 2 · `t2_l8` | 620/620 | 198 | 29 / 35 | 30 | 13 |
| Circus · `circus7` | 1.274/1.275 | 156 | 44 / 31 | 492 | 47 |
| **Total** | **3.914/3.915** | **972** | **228 / 143** | **548** | |

Se contaron las listas por objeto de `parts`. Una propiedad repetida en 221 luces cuenta 221 veces. Las 548 entradas no representan 548 errores distintos. Un tiro intentado tampoco implica una colisión válida. Un manejador puede requerir un estado de la ROM que esta secuencia no alcanza. La columna Start muestra cierres de la matriz durante la ventana de la tecla. Solo T2 tiene verificación de partida completa en esta auditoría.

- **Circus.** El escenario ejecutó `TrotoLeft_Hit` y sus temporizadores, posición 12 y pulso 45 en ambas bibliotecas originales del ensayo. El objeto sin vincular es un decal anónimo. De las 492 entradas, 221 son intensidad, 160 mezcla de iluminación y 94 velocidad de encendido. Se observaron 26 lámparas con la biblioteca incluida y 25 con la nueva. Conviene contrastar la secuencia con una traza nativa antes de atribuir el cambio a un defecto.
- **T2.** Las 30 entradas son de intensidad. En el lote se activó la ayuda de bola incluso con la biblioteca incluida. La partida en Edge comprueba por separado el servicio real.
- **LOTR.** 15 usos de `Fader` y dos de `SlingshotThreshold`. **South Park** presenta sobre todo transformaciones y mezcla de luz. **F-14** conserva color, color completo e imagen lateral sin modelar en las piezas detectadas.

## 7. Qué cambió en las pruebas y cómo repetirlo

- Los ejemplos y pruebas nativas buscan primero `../vpinball/src/scripts`, luego la ubicación anterior y finalmente la biblioteca incluida. [El parser](../crates/vpw-vbscript/tests/corpus.rs) prueba también la web de forma explícita y falla si falta el corpus obligatorio.
- El sondeo informa `start_switches` y `fallback_ball`. [El ejecutor](../tools/table_corpus.py) propaga el directorio alternativo al navegador con `--browser`. Playwright intercepta únicamente el módulo Vite de scripts en la sesión de prueba. Sin sustitución usa el paquete normal.
- Cargo dio 1.366 pruebas aprobadas al inicio y 1.367 tras añadir el control de scripts web. Se usaron las ROM locales disponibles. No se encontraron mensajes de omisión `skipped:` en el último registro. Algunas pruebas pueden retornar pronto si faltan recursos. Pasaron también los tres casos Python del ejecutor, el formato del workspace y Clippy para `vpw-game` y `vpw-vbscript` con todos sus objetivos.
- El [inventario actualizado](parity.md) revisa 19 archivos seleccionados. Con el mismo Rust había 210 coincidencias sobre 322 nombres en agosto y 220 sobre 398 en diciembre. La búsqueda incluye comentarios, pruebas y coincidencias parciales. No cubre todo PinMAME, la interfaz o los shaders. El cambio de denominador no mide un retroceso del jugador.

Ejemplo local en PowerShell desde el proyecto, con la mesa de T2 ya extraída, el WASM construido y los recursos disponibles en este equipo. El segundo comando de juego debe señalar el fallo con los scripts originales de diciembre.

```powershell
$env:VPW_BROWSER_CHANNEL = 'msedge'
python -B tools/table_corpus.py target/t2.vpx --roms C:/SHARED/vpinball --seconds 12 --release --browser --report target/t2-incluido.json
python -B tools/table_corpus.py target/t2.vpx --roms C:/SHARED/vpinball --seconds 12 --release --browser --scripts ../vpinball/src/scripts --report target/t2-original.json
```

Para la tercera variante, copiar los 74 archivos a un directorio de ensayo y cambiar únicamente `If swStartButton = 13` por `If IsEmpty(swStartButton) Or swStartButton = 13` en `WPC.vbs`. La copia local está en `target/audit-start-only`. Los informes de esta corrida son `target/audit-contract-{bundle,raw,guard}.json`. Son temporales y no se distribuyen con el código.

## 8. Orden de trabajo propuesto

1. Conservar la adaptación de Start. Antes de sincronizar scripts, exigir prueba de partida y probar puerta y tilt. Registrar por separado las bolas creadas por la ROM y las inyectadas por las pruebas.
2. Añadir regresiones de lanzador pesado y pulso 10 de F-14. Portar ambos arreglos de forma independiente y comprobar que el caso de masa 1 y el multiplexor 14 siguen funcionando.
3. Leer, conservar y propagar `PHPR`. Cubrir archivos sin etiqueta, perfil inválido, 10.8 y 10.9. Separar los arreglos comunes de las reglas específicas antes de tocar masa, restitución o fricción. Validar después el relé 80B y los laterales del gabinete.
4. Recoger trazas nativas con versiones fijadas, mismas ROM, estado inicial, entradas y tiempos. Comparar el primer evento divergente, no solo la puntuación final. Priorizar el rotor de Circus, iluminación, BSMT2000 y el diálogo de la placa de sonido WPC.
5. Ampliar la cobertura por familia, con una prueba de crédito, servicio, drenaje y fin de partida por mesa, y un conjunto independiente de ejemplos VPZ para la integración continua.
