---
default: minor
---

# La structure du projet : modules, SDK, dossiers et bibliothèques

**Fichier › Structure du projet…** (**Ctrl+Alt+Maj+S**) liste les modules du projet : les modules Maven de l'arbre des `pom.xml`, les projets Gradle de `settings.gradle`, les membres d'un espace de travail Cargo et les paquets d'un espace de travail npm ou pnpm. Pour chacun : son SDK et son niveau de langage quand le build les précise (version de Java, toolchain, édition de Rust, `engines` de Node.js, cible de TypeScript), ses dossiers de sources et de tests, et ses bibliothèques, avec un filtre. La fenêtre est en lecture seule ; le bouton **Ouvrir** ouvre le fichier de build du module pour le changer.
