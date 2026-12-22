---
default: minor
---

# Git par blocs de modifications : annuler des lignes, valider une partie d'un fichier

Un clic sur la marque d'une modification dans la gouttière de l'éditeur ouvre une fenêtre avec les anciennes lignes et **Annuler les modifications des lignes**, qui remet le bloc comme il est dans HEAD. **Ctrl+Alt+Z** fait de même pour le bloc du curseur, et l'action est aussi dans le menu contextuel du texte et dans celui de la gouttière. C'est une modification du document comme une autre : **Ctrl+Z** la reprend.

Dans la fenêtre **Commit**, le fichier sélectionné montre ses blocs de modifications, chacun avec sa case à cocher : seuls les blocs cochés sont validés, la copie de travail ne change pas et le reste du fichier reste une modification. Un fichier dont une partie des blocs est décochée a une case à moitié cochée.
