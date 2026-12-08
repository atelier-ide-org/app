---
default: minor
---

# Se connecter à GitHub et cloner un de ses dépôts

La fenêtre **Cloner un dépôt** a une partie GitHub. **Se connecter à GitHub** lance la connexion de la CLI GitHub (`gh`) : l'IDE affiche le code à saisir sur la page que GitHub ouvre dans le navigateur, puis fait de `gh` le fournisseur d'identifiants de Git pour github.com (`gh auth setup-git`), pour que les dépôts privés se clonent sans mot de passe.

Une fois connecté, la fenêtre liste les dépôts du compte, les derniers poussés d'abord, avec un champ pour chercher : un clic sur un dépôt remplit son URL.
