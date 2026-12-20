"""Génère ui/smoke.png : filaments de fumée bleu hextech (se répète horizontalement).
   python3 tools/make_smoke.py"""
import numpy as np
from PIL import Image

W, H = 640, 256
rng = np.random.default_rng(7)

def blur(a, sx, sy):
    """Flou gaussien anisotrope, cyclique (donc répétable), via FFT."""
    fx = np.fft.fftfreq(a.shape[1])[None, :]
    fy = np.fft.fftfreq(a.shape[0])[:, None]
    k = np.exp(-2 * (np.pi ** 2) * ((sx * fx) ** 2 + (sy * fy) ** 2))
    return np.real(np.fft.ifft2(np.fft.fft2(a) * k))

yy = np.arange(H)[:, None]; xx = np.arange(W)[None, :]
# filaments = lignes où un bruit lissé passe par zéro (« ridged noise »), à plusieurs échelles
a = np.zeros((H, W))
for sx, sy, w, thick in [(70, 9, 1.0, .10), (40, 6, .8, .07), (22, 3.5, .5, .06)]:
    n = blur(rng.standard_normal((H, W)), sx, sy)
    n /= n.std()
    a += w * np.exp(-(n / thick / 2.2) ** 2)
v = np.clip(a / 1.6, 0, 1) ** 1.2
# masque vertical : plus dense au centre, fondu vers les bords
mask = np.exp(-((yy - H * .55) / (H * .32)) ** 2)
a = v * mask * 0.95
rgb0 = np.array([20, 120, 255.]); rgb1 = np.array([120, 235, 255.])
t = np.clip(a * 1.6, 0, 1)[..., None]
rgb = rgb0 * (1 - t) + rgb1 * t
img = np.dstack([rgb, np.clip(a * 255 * 1.3, 0, 255)]).astype(np.uint8)
Image.fromarray(img, "RGBA").save("ui/smoke.png", optimize=True)
print("ok")
