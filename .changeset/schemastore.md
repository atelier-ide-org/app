---
default: minor
---

# Schémas JSON et YAML de SchemaStore

Le catalogue de SchemaStore (schemastore.org) donne le schéma de centaines de fichiers JSON et YAML d'après leur nom ou leur place (`tsconfig.json`, `.gitlab-ci.yml`, `docker-compose.yml`…) : il est téléchargé une fois, gardé dans le dossier de données d'Atelier et renouvelé chaque semaine ; le schéma d'un fichier est téléchargé la première fois qu'il sert, et gardé aussi. Sans réseau, ce qui a été gardé sert. Les problèmes, la complétion et les infobulles viennent de ce schéma ; ceux des plugins passent avant, et l'adresse qu'un fichier nomme (`$schema`) est elle aussi téléchargée. La barre d'état montre le schéma du fichier JSON ou YAML ouvert, et un clic en choisit un autre pour ce fichier (automatique, aucun, ou un schéma du catalogue), gardé d'une session à l'autre. Un réglage (Éditeur › Général) éteint les téléchargements.
