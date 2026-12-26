# capture/share-to-devotion · Send something to Devotion from the Share menu

**State** : to specify

**Implements** : [Sign-in from the installed app](../../platform/sign-in/installed-app.md)

**Goal** : A photo, a link or a PDF goes from any iPhone app to Devotion in two taps.

**Scope** :

- A Share extension in the installed iPhone app: pick a database or a page, or leave it to sort later.
- A picture or a PDF goes through the document reading that exists. A link becomes a bookmark.
- Without network, the item waits on the phone and is sent once.

**Done when** : From Safari, Photos and Files, an item shared to Devotion is there once, with its source.

**Start** : Native code in `src-tauri/`. To settle: how the extension reads the session kept by the app.
