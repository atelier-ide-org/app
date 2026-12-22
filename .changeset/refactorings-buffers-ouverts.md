---
default: patch
---

# Les refactorisations lisent les fichiers ouverts dans leur éditeur

Changer la signature (JavaScript, TypeScript, Rust) et renommer lisent un fichier ouvert dans son éditeur, avec ses modifications non enregistrées, et non plus sur le disque : les appels et les noms changent à leur place, même quand le fichier a changé depuis son dernier enregistrement. Un fichier ouvert change dans son éditeur et s'annule en une fois ; seuls les fichiers qui ne sont pas ouverts sont écrits sur le disque. Avant un renommage, le serveur de langage reçoit le texte des fichiers ouverts qui ont changé sans être affichés, pour que les places qu'il donne soient celles de l'éditeur.
