---
default: minor
---

# Orthographe des noms du code

La vérification de l'orthographe lit aussi les noms que le code déclare (après `fn`, `let`, `const`, `class`, `def`, `function`…), mot par mot : `parseHttpRequest`, `snake_case`, `MAX_SIZE` et les chiffres séparent les mots. Les noms seulement utilisés (ceux des bibliothèques) ne sont pas lus, ni les mots de deux lettres, ni les abréviations courantes (`ctx`, `cfg`, `idx`, `args`, `impl`…), ni les sigles d'un nom en camelCase, ni les mots ajoutés au dictionnaire. Alt+Entrée sur un mot mal écrit d'un nom propose « Renommer en … » avec les suggestions, par le renommage du langage. Un réglage (Éditeur › Général) l'éteint.
