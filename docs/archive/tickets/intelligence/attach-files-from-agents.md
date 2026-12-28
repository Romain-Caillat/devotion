# `intelligence/attach-files-from-agents` · doing (écrit et testé, essai réel restant)

**Pourquoi** — Un agent qui dessine un schéma ou prépare un PDF ne
pouvait pas le mettre dans Devotion : `add_images` ne prend qu'une
adresse publique, donc il fallait publier le fichier ou le glisser à la
main.

**Périmètre** — `request_upload` donne une adresse à usage unique
(15 min, 50 Mo, mêmes types que l'envoi d'une personne) ; le shell de
l'agent y envoie le fichier. `add_files` pose une image ou un document
dans le texte d'une page, sous un titre ou à la fin. `add_images`
accepte aussi un fichier envoyé. Sur une page que la personne a touchée,
accord d'abord. « Annuler » retire le fichier de la page.

**Fini quand** — Claude Code place une image locale dans une page, sans
la publier nulle part.

**Origine** — Conversation du 24 déc. 2026 (schéma du serveur).
