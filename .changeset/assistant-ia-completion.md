---
default: minor
---

# Complétion en ligne de l'assistant IA

Comme la complétion d'une ligne entière d'IntelliJ et Copilot, une pause dans la frappe en fin de ligne (ou devant des parenthèses fermantes) demande au fournisseur choisi pour la complétion dans l'assistant IA la suite du code, affichée en gris italique après le curseur ; ses lignes suivantes s'affichent dans un cadre sous la ligne. Tab l'accepte en une seule étape d'annulation, Ctrl+→ accepte le mot suivant, Échap l'ignore ; toute autre modification ou tout déplacement du curseur la fait disparaître, et taper son début garde le reste. Ces touches ne servent à la suggestion que lorsqu'elle est affichée et se changent dans Paramètres › Raccourcis clavier (`ai.inline.accept`, `ai.inline.accept_word`, `ai.inline.dismiss`, `ai.inline.toggle`). Le bouton « IA » de la barre d'état montre l'état (activée, en cours, erreur, désactivée) et l'active ou la désactive d'un clic.

Rien n'est envoyé quand elle est désactivée ou qu'aucun fournisseur n'est choisi pour la complétion, ni depuis les fichiers `.env*`, `*.pem`, `*.key`, les clés SSH (`id_rsa*`…) et les fichiers dont le nom contient `secret` ou `credential`. Seuls 6000 caractères avant le curseur et 2000 après, coupés en fin de ligne, sont envoyés ; la réponse est nettoyée (blocs Markdown, phrases d'introduction, ligne répétée, texte déjà présent après le curseur) et limitée à dix lignes.
