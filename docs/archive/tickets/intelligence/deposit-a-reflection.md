# `intelligence/deposit-a-reflection` · doing (livré, essai réel restant)

**Fait (13 nov. 2026)** — outil `deposit` : page + bases (colonnes,
vues, agenda) + fiches + images en un appel, générique. Vues :
`create_view` et `views` au `create_database`, sans validation,
retirées par « Tout annuler ». Images : `add_images` télécharge (garde
`outbound_http`, 10 Mo, octets d'image vérifiés) et pose la couverture,
seulement sur ce que l'agent a créé. Fiches dans une base neuve de
l'agent : écrites tout de suite, une valeur douteuse cochée dans une
colonne « À vérifier » au lieu de bloquer. Essayé le 13 nov. 2026 avec Claude Code (`claude -p`) contre un
serveur d'essai sur PCT 101 : à l'ouverture il cherche, n'écrit rien et
propose le dépôt ; au « vas-y » un seul dépôt crée page, base de 15
étapes horodatées, vues et réglage agenda (alarme 30 min), seules les 4
heures estimées cochées « À vérifier ». L'essai a corrigé deux défauts :
heures sans secondes refusées (`iso_date`), liens bâtis sur `Host` au
lieu de l'adresse publique. Reste : l'essai depuis le téléphone.

**Pourquoi** — Devotion doit être le prolongement complet d'une
réflexion : ce qui s'est dit avec Claude y arrive entier, structuré,
avec images, liens et dates, en un geste. Aujourd'hui il faut une tâche
et une suite d'appels, sans vues ni images, et les fiches attendent une
relecture.

**Périmètre**
- Un outil de dépôt : en un appel, une page (texte), ses bases
  (colonnes, fiches) et leurs vues. Tout y est neuf, donc rien n'attend
  de relecture ; une valeur douteuse s'écrit avec une marque « à
  vérifier » au lieu de bloquer.
- Vues, au dépôt et sur une base existante : tableau, kanban,
  calendrier, galerie, frise, avec tri, filtre et regroupement. Ajouter
  une vue ne change aucune donnée : sans validation.
- Images : l'agent donne une adresse, Devotion télécharge et garde le
  fichier (décision du 12 nov. : un lien distant casse avec le temps).
  Par la garde de `outbound_http`, taille bornée.
- Liens : dans le texte et dans une colonne.
- La base est rangée dans la page ; l'afficher dans le corps de la page
  s'appuie sur `databases/embed-linked-views`.
- Rien de propre au voyage : l'outil décrit une page, des bases et des
  vues. Il vit dans `actions`, l'assistant de Devotion le reçoit aussi.

**Fini quand** — « Pose-moi ce programme dans Devotion » donne en un
geste la page Amsterdam : un résumé, une base Étapes (date et heure,
lieu, quartier, lien, image, note), ses vues par jour, calendrier et
galerie, et Claude donne le lien. Le même outil sert un second cas sans
rapport (un projet ou un apprentissage) sans être modifié.

**Origine** — Conversation du 12 nov. 2026 ; retours 2 et 3 du
1er nov. 2026.
