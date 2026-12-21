---
default: minor
---

# Modifier la signature, et les refactorings du serveur de langage qui passent par une commande

**Ctrl+F6** ouvre **Modifier la signature** sur la fonction ou la méthode au curseur (son nom, ses paramètres, ou un appel) : renommer, réordonner, ajouter, retirer ou renommer ses paramètres, avec la valeur que les appels donnent à un nouveau paramètre. La déclaration, son corps (paramètres renommés) et les appels trouvés par le langage suivent. En Java, jdtls fait la modification, méthodes redéfinies comprises ; en JavaScript, TypeScript et Rust, l'IDE la fait lui-même.

**Refactor This** (**Ctrl+Alt+Maj+T**) propose aussi les refactorings que le serveur de langage fait en exécutant une commande (extraire une méthode, changer la signature… de jdtls) : l'IDE exécute la commande et applique les modifications que le serveur renvoie, dans les fichiers ouverts (annulables d'un coup) comme dans les autres, création, renommage et suppression de fichiers compris.
