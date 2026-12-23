---
default: minor
---

# Le visualiseur web sous Linux

Le visualiseur web s'ouvre aussi sous Linux, avec WebKitGTK, dans la fenêtre principale de l'IDE comme sous Windows et macOS. Il a besoin d'une fenêtre X11 : sous Wayland, il dit comment lancer l'IDE avec X11 (par XWayland) et propose d'ouvrir la page dans le navigateur du système. WebKitGTK 4.1 doit être installé (`libwebkit2gtk-4.1`).
