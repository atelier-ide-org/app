---
default: minor
---

# Assistant IA multi-fournisseur

L'assistant IA parle à plusieurs fournisseurs : Anthropic (Claude), OpenAI, Google Gemini, Mistral, un serveur Ollama local et tout serveur compatible OpenAI (OpenRouter, Groq, DeepSeek, LM Studio, vLLM…) par son URL de base. Les réponses arrivent en continu et peuvent être interrompues ; les erreurs donnent le statut HTTP et le message de l'API, un refus du modèle est affiché comme tel.

La page **Paramètres › Outils › Assistant IA** ajoute, renomme et supprime les fournisseurs, avec leur URL, leur clé d'API, un bouton « Tester la connexion » et la liste des modèles à proposer. Chaque usage (chat, complétion en ligne, message de commit, actions IA) a son fournisseur et son modèle ; la complétion en ligne se désactive et son délai se règle. L'assistant est éteint tant qu'aucun fournisseur n'est configuré, et la page dit ce qui est envoyé (la conversation, le code sélectionné, le code autour du curseur) : avec Ollama, tout reste sur la machine.

Les clés d'API sont gardées dans le magasin d'identifiants du système (Gestionnaire d'identifiants de Windows, Trousseau de macOS, Secret Service sous Linux), jamais dans les paramètres ni dans leur export ; à défaut, `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY` et `MISTRAL_API_KEY` sont lues. L'export des paramètres emporte la liste des fournisseurs et les choix de modèles, sans les clés.
