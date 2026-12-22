---
default: minor
---

# Profileur : les profils de samply dans l'IDE

Profiler un programme Rust ou natif enregistre son profil avec samply (`samply record --save-only --unstable-presymbolicate`) puis l'affiche dans la fenêtre Profileur, en flame graph et en liste de fonctions, au lieu de l'ouvrir dans le navigateur. Les fonctions sont nommées avec les symboles que samply écrit à côté du profil, sinon par leur bibliothèque et leur adresse. « Ouvrir dans le navigateur » montre toujours le profil dans le Firefox Profiler (`samply load`). Un profil samply (`.json.gz`) de l'arborescence s'ouvre aussi dans le Profileur.
