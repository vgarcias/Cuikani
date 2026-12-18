# Paleta de Colores: Cuikani UI (`now.jpg`)

Una paleta en **modo oscuro (Dark Mode)** de alto contraste, diseñada para aplicaciones de escritorio o web multimedia. Combina superficies en tonos carbón-azulado profundo con acentos vibrantes en rosa coral, verde esmeralda y violeta para indicar acciones y estados en tiempo real.

---

## 1. Superficies y Fondos (Neutros Oscuros)

| Rol | Muestra | Hex | Uso sugerido |
| :--- | :---: | :---: | :--- |
| Fondo Principal (App) | ![#14151E](https://placehold.co/24x24/14151E/14151E.png) | `#14151E` | Fondo general de la ventana y barra inferior |
| Superficie / Tarjetas | ![#1D1F2A](https://placehold.co/24x24/1D1F2A/1D1F2A.png) | `#1D1F2A` | Panel del formulario, tarjetas de descarga y contenedores |
| Input / Campo de texto | ![#12131A](https://placehold.co/24x24/12131A/12131A.png) | `#12131A` | Fondos de cajas de entrada (URL) y pistas de barras de progreso |
| Botón Secundario / Borde | ![#2B2E3D](https://placehold.co/24x24/2B2E3D/2B2E3D.png) | `#2B2E3D` | Botones neutros ("Pegar", "Mostrar", "Cambiar...") y divisores |

---

## 2. Tipografía

| Rol | Muestra | Hex | Uso sugerido |
| :--- | :---: | :---: | :--- |
| Texto Principal | ![#F4F4F6](https://placehold.co/24x24/F4F4F6/F4F4F6.png) | `#F4F4F6` | Títulos, nombres de canciones, texto activo e inputs |
| Texto Secundario | ![#9499B3](https://placehold.co/24x24/9499B3/9499B3.png) | `#9499B3` | Subtítulos, etiquetas ("ENLACE DE YOUTUBE"), metadatos y contadores |

---

## 3. Acciones y Acentos de Marca

| Rol | Muestra | Hex | Uso sugerido |
| :--- | :---: | :---: | :--- |
| Primario / Rosa Coral | ![#FF3E6C](https://placehold.co/24x24/FF3E6C/FF3E6C.png) | `#FF3E6C` | Botón de acción principal ("Descargar MP3") y barra de descarga activa |
| Secundario / Lila Suave | ![#9D6B94](https://placehold.co/24x24/9D6B94/9D6B94.png) | `#9D6B94` | Botón secundario destacado ("Abrir reproductor") |
| Insignia / Púrpura Oscuro | ![#3B2952](https://placehold.co/24x24/3B2952/3B2952.png) | `#3B2952` | Fondo de etiqueta de calidad ("MP3 · mejor calidad") |

---

## 4. Estados del Sistema (Feedback)

| Estado | Muestra | Hex | Uso sugerido |
| :--- | :---: | :---: | :--- |
| Éxito / Listo | ![#34D38B](https://placehold.co/24x24/34D38B/34D38B.png) | `#34D38B` | Texto de completado, barra al 100%, borde de éxito e indicador inferior |
| Descargando / En curso | ![#FF3E6C](https://placehold.co/24x24/FF3E6C/FF3E6C.png) | `#FF3E6C` | Progreso de descarga activa |
| Procesando / Convirtiendo | ![#9B6DFF](https://placehold.co/24x24/9B6DFF/9B6DFF.png) | `#9B6DFF` | Texto y barra de estado durante la conversión a MP3 |

---

## 5. Miniaturas / Degradados de Iconos

Para mantener la cohesión visual en los avatares de las pistas, la interfaz utiliza degradados vibrantes:

* **Azul a Índigo:** `#4FACFE` → `#6C5CE7`
* **Naranja a Coral:** `#FF9A00` → `#FF3E6C`
* **Verde Agua a Cian:** `#10B981` → `#06B6D4`

---

## 6. Variables CSS (Referencia rápida)

```css
:root {
  /* Superficies */
  --bg-app: #14151E;
  --bg-surface: #1D1F2A;
  --bg-input: #12131A;
  --bg-button-neutral: #2B2E3D;
  --border-subtle: #2D3040;

  /* Texto */
  --text-primary: #F4F4F6;
  --text-secondary: #9499B3;

  /* Marca y Acciones */
  --accent-primary: #FF3E6C;
  --accent-secondary: #9D6B94;
  --badge-bg: #3B2952;

  /* Estados */
  --status-success: #34D38B;
  --status-downloading: #FF3E6C;
  --status-converting: #9B6DFF;
}
```

## 7. Consejos de implementación

* **Jerarquía de elevación:** Usa `#12131A` para elementos hundidos (campos de texto y pistas de barras de progreso) y `#1D1F2A` con un borde sutil de `1px solid #2D3040` para tarjetas elevadas.
* **Borde de estado completado:** En las tarjetas terminadas, aplica un borde sutil en verde translúcido (`rgba(52, 211, 139, 0.35)`) para diferenciarlas rápidamente de las descargas en curso sin saturar la vista.