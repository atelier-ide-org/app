---
default: minor
---

# Un libellé dans l'historique local avant chaque refactorisation

Comme IntelliJ, Atelier pose un libellé « Avant : <refactorisation> » dans l'historique local du projet avant un renommage, un changement de signature, un déplacement, une extraction (variable, constante, méthode), un inline ou une refactorisation proposée par le serveur de langage. Les modifications qu'un serveur de langage demande sur plusieurs fichiers reçoivent aussi le leur, sauf juste après une refactorisation qui a déjà posé le sien. On revient ainsi à l'état d'avant depuis Local History.
