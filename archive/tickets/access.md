# Archive — Épic `access`

Authentification, permissions et partage. 4 livraisons, fin juin à
mi-juillet 2026.

Référence d'origine : anciennes stories 4.1 à 4.4.
Reste à faire dans cet épic : appareils, chiffrement, audit, fichiers
signés, et surtout l'activation réelle du contrôle en écriture — voir
`TICKETS.md`.

| Ticket | Ce que ça a apporté | Ex-story |
| --- | --- | --- |
| `access/authenticate-users` | Connexion, session qui se prolonge seule, déconnexion ; jetons jamais stockés en clair | 4.1 |
| `access/build-permission-graph` | Moteur de droits en mémoire, héritage par la hiérarchie des pages | 4.2 |
| `access/share-and-revoke` | Partage à une personne ou au foyer, révocation en cascade | 4.3 |
| `access/share-via-guest-links` | Liens de partage à durée limitée, consultation sans compte | 4.4 |
| `access/enforce-write-authorization` | Plus rien ne se lit ni ne s'écrit sans être connecté (sauf connexion, sondes de santé et affichage d'un fichier) ; chacun ne voit et ne modifie que ce qui lui est ouvert, y compris en édition en direct ; le temps réel, éteint depuis l'arrivée des comptes, remarche ; le mode mur demande une connexion | 25 sept. 2026 |
| `access/hide-inaccessible-objects` | Ce qu'on n'a pas le droit de voir n'existe plus nulle part : ni dans la recherche, ni dans les relations, les filtres, les liens et mentions, les widgets | 25 sept. 2026 |

La réserve sur le contrôle d'accès en écriture, notée ici avant le
25 septembre 2026, est levée par `access/enforce-write-authorization`.
