#!/usr/bin/env python3
"""Quita el fondo gris texturizado del logo de Globbie y lo deja en un PNG cuadrado
de 1024 px con fondo transparente (docs/logo/globbie-logo.png).

Uso: python3 -I tools/logo_cutout.py <logo_original.png> docs/logo/globbie-logo.png
Necesita numpy, scipy y Pillow.

Despues, para regenerar todos los iconos de la app (icon.ico, icon.icns y PNG):
    cd ui && npx tauri icon ../docs/logo/globbie-logo.png -o <carpeta_temporal>
y copiar a src-tauri/icons/ solo los archivos que ya existen alli (sin android/ ni ios/).
El logo de la barra lateral es ui/src/assets/globbie-logo.png (el mismo, a 256 px).
"""
import sys

import numpy as np
from PIL import Image
from scipy import ndimage as ndi

src, dst = sys.argv[1], sys.argv[2]
img = np.asarray(Image.open(src).convert("RGB")).astype(np.float32)
h, w, _ = img.shape
mx, mn = img.max(2), img.min(2)
chroma = mx - mn
lum = img @ np.array([0.299, 0.587, 0.114], np.float32)

# 1) Pixeles con aspecto de fondo: grises o pardos apagados (poca saturacion) de luminosidad media.
#    Los colores del logo (rojo, rosa, amarillo, cian) estan muy saturados; el negro y el blanco quedan fuera por luz.
sat = chroma / np.maximum(mx, 1)
bg_like = (sat < 0.33) & (lum > 88) & (lum < 225)
lab, n = ndi.label(bg_like)
# Fondo exterior: lo que se alcanza desde el borde sin cruzar los contornos negros.
border_labels = np.unique(np.concatenate([lab[0], lab[-1], lab[:, 0], lab[:, -1]]))
border_labels = border_labels[border_labels > 0]
bg = np.isin(lab, border_labels)
# Fondo que asoma dentro del dibujo (triangulos huecos, huecos entre picos): zonas grises anchas.
# La apertura borra las lineas finas de mezcla entre puntos de la trama, que no son fondo.
inner = ndi.binary_opening(bg_like & ~bg, iterations=2)
lab2, n2 = ndi.label(inner)
sizes2 = ndi.sum(np.ones_like(lab2), lab2, index=np.arange(1, n2 + 1))
big = np.zeros(n2 + 1, bool)
big[1:] = sizes2 >= 250
patch = ndi.binary_fill_holes(ndi.binary_closing(big[lab2], iterations=4))
# Dentro de esas zonas, las motas oscuras del grano tambien son fondo; los contornos gruesos no.
outline = ndi.binary_opening(lum < 80, iterations=3)
bg |= patch & ~outline
# Manchas pardas del grano pegadas al fondo: se absorben si estan poco saturadas.
grow_like = (sat < 0.5) & (lum > 88) & (lum < 225)
lab3, _ = ndi.label(bg | grow_like)
bg = np.isin(lab3, np.unique(lab3[bg]))

# 2) Primer plano = lo demás, sin motas sueltas del grano del fondo.
fg = ~bg
fg = ndi.binary_opening(fg, iterations=1)
lab, n = ndi.label(fg)
sizes = ndi.sum(np.ones_like(lab), lab, index=np.arange(1, n + 1))
keep = np.zeros(n + 1, bool)
keep[1:] = sizes >= 220
fg = keep[lab]
fg |= ndi.binary_fill_holes(fg) & ~bg  # huecos interiores que no son fondo

# 3) Borde suave: en la franja de fondo que toca el dibujo, el pixel es mezcla de contorno
#    negro y gris del fondo. Se estima el gris local y se saca la opacidad del negro.
bgf = bg.astype(np.float32)
local_bg = ndi.gaussian_filter(lum * bgf, 12) / np.maximum(ndi.gaussian_filter(bgf, 12), 1e-3)
dist = ndi.distance_transform_edt(~fg)
band = (dist > 0) & (dist <= 3.5)
alpha = fg.astype(np.float32)
a_band = np.clip((local_bg - lum) / np.maximum(local_bg, 1.0), 0, 1)
a_band = np.clip((a_band - 0.08) / 0.92, 0, 1)  # el grano del fondo no cuenta
alpha[band] = a_band[band]

rgb = img.copy()
rgb[band] = 0  # en la franja, el color es el del contorno (negro)
out = np.dstack([rgb, alpha * 255]).round().clip(0, 255).astype(np.uint8)

# 4) Recorte cuadrado alrededor del dibujo, con un 2 % de margen, y salida a 1024 px.
ys, xs = np.nonzero(out[..., 3] > 5)
x0, x1, y0, y1 = xs.min(), xs.max() + 1, ys.min(), ys.max() + 1
side = max(x1 - x0, y1 - y0)
size = side + 2 * int(side * 0.02)
canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))
canvas.paste(Image.fromarray(out[y0:y1, x0:x1], "RGBA"), ((size - (x1 - x0)) // 2, (size - (y1 - y0)) // 2))
canvas.resize((1024, 1024), Image.LANCZOS).save(dst, optimize=True)
print(f"{dst}: 1024x1024, dibujo en ({x0},{y0})-({x1},{y1}) del original")
