---
default: patch
---

# Les modifications d'un serveur de langage vont dans l'éditeur ouvert

Quand un serveur de langage modifie un fichier ouvert (refactorisation, renommage, déplacement), les modifications sont faites dans l'éditeur, à leur place, et s'annulent en une fois : le curseur, les blocs repliés et les marques restent sur leur code, et le fichier n'est pas écrit sur le disque, même avec des modifications non enregistrées. Un fichier ouvert que le serveur renomme est déplacé tel qu'il est sur le disque, et son onglet le suit sans perdre ce qui n'était pas enregistré. Les fichiers qui ne sont pas ouverts restent écrits sur le disque.
