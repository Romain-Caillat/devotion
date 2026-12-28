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
| `platform/translate-the-interface` | L'interface entière en français (anglais au choix), langue retenue sur le compte et appliquée sur chaque appareil ; dates, nombres et pluriels suivent la langue ; les refus du serveur s'affichent traduits. Les règles de traduction vivent dans `MEMORY.md`. Deux tests instables passent à `platform/stabilize-flaky-tests` | 28 sept. 2026 |
| `platform/gather-settings` | Un seul écran Réglages qui défile, avec un sommaire (bande en haut sur téléphone) ; la barre latérale ne garde que « Settings » et l'état des sauvegardes en cas de problème ; journal d'audit réservé aux administrateurs | 27 sept. 2026 |
| `platform/deploy-self-hosted` | Installation en une commande, HTTPS, mise en route sans mot de passe, vérification de santé, serveur sans droits d'administrateur. En service sur le Proxmox, joignable par NetBird seulement, disque chiffré, certificat renouvelé par Traefik ; compte propriétaire et iPhone en place. Procédure : `docs/install.md`. 🔴 NON MESURÉ : que la limitation des essais voie la vraie adresse des appareils NetBird | 7 oct. 2026 |

## Archived with the doc-kit migration, 26 December 2026

Written and tested. Trials left: `docs/tickets/trials/`.

| Ticket | What it brought | Delivered |
| --- | --- | --- |
| [`platform/act-from-the-palette`](platform/act-from-the-palette.md) | `Cmd+K` finds everything in the tree, goes places and acts | 26 Dec 2026 |
| [`platform/report-ui-feedback`](platform/report-ui-feedback.md) | Debug mode: point at an element and report it | 27 Sep 2026 |
| [`platform/adapt-mobile-layout`](platform/adapt-mobile-layout.md) | Phone layout: bottom bar, sheets, touch targets, long press | 26 Sep 2026 |
| `platform/restrict-page-content` | The browser and the installed app run only Devotion's own scripts and send data only to its server | 26 Dec 2026 |
| `platform/watch-dependencies` | Known vulnerabilities looked for each week and at each package change | 26 Dec 2026 |
| `platform/check-backups` | Each backup is read back in full before it counts | 26 Dec 2026 |
