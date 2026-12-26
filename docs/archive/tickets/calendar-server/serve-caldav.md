# `calendar-server/serve-caldav` · doing

✅ Livré le 25 septembre 2026 : chaque colonne date d'une base devient
un calendrier en lecture seule, avec des mots de passe d'application
révocables. **Reste** : qu'une vraie application calendrier (iPhone,
Mac, DAVx⁵) s'y connecte, ce qui n'a jamais été essayé ; l'adresse
affichée dans l'application native n'est sans doute pas la bonne.

**Pourquoi** — Voir son agenda Devotion dans l'application calendrier
native du téléphone, sans passer par le navigateur.

**Périmètre** — Un service d'agenda standard, avec des identifiants
dédiés par application ; toute base porteuse de dates y est exposée.
Fuseaux horaires gérés correctement.

**Fini quand** — L'agenda du système d'exploitation s'y connecte et
affiche les entrées, sans configuration exotique.

**Origine** — `epics.md` Story 6.1
