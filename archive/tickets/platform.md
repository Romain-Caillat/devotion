# Archive — Épic `platform`

Sauvegarde, installation, reprise, langue, mobile.
Journal historique : ce qui a été livré, pas ce qui reste à faire.
Les décisions durables qui en sont issues vivent dans `MEMORY.md`.

| Ticket | Ce que ça a apporté | Livré |
| --- | --- | --- |
| `platform/back-up-and-restore` | Sauvegarde automatique chiffrée (base, fichiers joints, clé des liens de partage), rotation, état visible dans la barre latérale, restauration vérifiée sur une installation vierge, refus propre quand le disque manque de place (sauvegardes et envois de fichiers). Procédure : `docs/backup.md` | 25 septembre 2026 |
| `platform/export-data` | « Export my data » : un zip dans des formats ouverts (Markdown, tableur, fichiers d'origine), limité à ce qu'on possède | 25 sept. 2026 |
| `platform/import-existing-data` | « Import data » : un export Notion (même découpé en plusieurs zips), un zip de notes Markdown ou CSV, ou un fichier seul ; aperçu avant validation, rapport de ce qui n'a pas été repris, réimport sans doublons | 25 sept. 2026 |
| `platform/encrypt-server-disk` | Le serveur Devotion (système, base, fichiers, secrets) est sur un volume chiffré, ouvert par une phrase secrète que le propriétaire tape après chaque redémarrage (`ssh -t proxmox devotion-unlock`). Le swap est chiffré, et l'ancienne copie en clair a été écrasée puis supprimée. Vérifié par un vrai redémarrage de la machine : swap rechiffré seul, Devotion fermé jusqu'à la phrase secrète, puis prêt une minute après l'ouverture. Procédure : `docs/install.md`, Encrypt the disk | 1er oct. 2026 |
