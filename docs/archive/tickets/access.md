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
| `access/register-devices` | Enregistrer ses appareils : de confiance (le portable, qui se connecte comme son propriétaire) ou restreint (l'écran mural, limité aux bases et tableaux de bord choisis), jumelés par un lien à usage unique ; liste avec dernière activité ; la révocation coupe tout, tout de suite | 25 sept. 2026 |
| `access/enforce-device-scope` | Un appareil restreint ne voit que sa liste, reçoit « introuvable » sur tout le reste (pages, recherche, liens, temps réel), ne peut qu'ajouter ou modifier des fiches dans ses bases autorisées, et ne voit aucun écran d'administration. Le filtre par niveau de chiffrement attend `access/enforce-encryption-tiers` | 25 sept. 2026 |
| `access/build-audit-log` | Un journal de sécurité, lisible par l'administrateur seul, filtrable : connexions et échecs, partages et droits, liens invités, appareils, mots de passe d'appli, exports, suppressions définitives, restaurations. Impossible à modifier ou effacer, même en base ; conservation réglable, 90 jours au moins | 25 sept. 2026 |
| `access/sign-file-urls` | Un fichier joint ne s'ouvre plus que par une adresse signée, valable quinze minutes, donnée à qui peut voir la page ; copiée puis réutilisée plus tard, elle ne donne plus rien. Images et vidéos se rechargent seules à l'expiration | 25 sept. 2026 |
| `access/drop-optional-auth-plumbing` | Plus aucun chemin interne n'accepte une requête sans utilisateur ni droits ; les routes de partage, sauvegarde, mise en route, calendrier et requêtes passent par le même contrôle. Aucun changement visible | 26 sept. 2026 |
| `access/rate-limit-sign-in` | Les essais répétés de mot de passe, de code de mise en route, de jumelage et de mot de passe d'appli sont bloqués pour un temps croissant ; l'écran dit combien attendre ; une seule ligne par blocage dans le journal | 26 sept. 2026 |
| `access/sign-in-from-app` | Dans l'appli iPhone, « Utiliser une clé d'accès » ouvre la feuille Safari du système sur le serveur : la clé iCloud passe avec Face ID, l'appli reçoit un code à usage unique (60 s, inutile sans le secret qu'elle garde) et l'échange contre sa session. Essayé par le propriétaire sur son iPhone. L'appli de bureau garde l'autorisation par un autre appareil | 2 oct. 2026 |

## Archived with the doc-kit migration, 26 December 2026

Written and tested. Trials left: `docs/tickets/trials/`.

| Ticket | What it brought | Delivered |
| --- | --- | --- |
| [`access/protect-values-and-show-rights`](access/protect-values-and-show-rights.md) | A protected value is never overwritten in clear, readers see they are readers | 26 Dec 2026 |
| [`access/sign-in-without-password`](access/sign-in-without-password.md) | Passkeys, approval by a trusted device, recovery link, no password | 26 Sep 2026 |
| [`access/manage-household`](access/manage-household.md) | Invite, let in and remove a household member | 27 Sep 2026 |
| [`access/account-menu`](access/account-menu.md) | Account menu, sign-out, change of account | 27 Sep 2026 |
