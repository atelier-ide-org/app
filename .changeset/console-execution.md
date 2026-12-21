---
default: minor
---

# La console d'exécution donne le code de sortie et l'état de chaque configuration

Une configuration d'exécution tourne dans un shell lancé pour elle seule, qui se termine avec le programme : la console finit par « Processus terminé avec le code de sortie N », comme dans IntelliJ. L'onglet de la console, le widget d'exécution et la liste des configurations montrent l'état du dernier lancement : en cours, réussi (code 0), en échec ou arrêté.

Le bouton Réexécuter de l'onglet, ou **Ctrl+F5** dans la console, relance la configuration (en arrêtant d'abord le lancement en cours) ; **Ctrl+F2** l'arrête (Ctrl+C, puis tout l'arbre de processus au second appui) et **Maj+F10** lance toujours la configuration choisie.
