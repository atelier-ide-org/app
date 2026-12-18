---
default: minor
---

# Un débogueur : points d'arrêt, pas à pas, pile d'appels et variables

Un clic sur le numéro d'une ligne pose un point d'arrêt (ou **Ctrl+F8**) ; il devient une coche quand le débogueur l'a placé, un cercle gris quand il n'a pas pu. Les points d'arrêt suivent leur ligne quand du code est ajouté au-dessus et sont gardés entre deux sessions.

**Maj+F9** (ou le bouton Déboguer de la barre de titre) débogue la configuration d'exécution choisie, sinon le fichier actif. La ligne où le programme est arrêté est surlignée dans l'éditeur. La fenêtre **Débogage** (**Alt+5**) montre la pile d'appels, les variables en arbre et la console, où une expression s'évalue. **F8**, **F7** et **Maj+F8** font le pas à pas principal, détaillé et sortant, **F9** reprend le programme, **Ctrl+F2** l'arrête.

Les adaptateurs sont téléchargés et vérifiés la première fois : codelldb pour Rust, js-debug pour Node.js, debugpy pour Python, java-debug (dans jdtls) pour Java.
