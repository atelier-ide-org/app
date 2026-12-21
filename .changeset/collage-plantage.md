---
default: patch
---

# Coller un gros texte ne fait plus planter l'IDE

Coller un gros texte, par exemple d'une seule ligne par-dessus un fichier plus long, pouvait arrêter l'IDE (« index out of bounds » dans l'éditeur). Une ligne qui n'existe plus est maintenant lue comme vide.
