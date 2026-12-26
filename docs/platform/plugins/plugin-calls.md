# Plugin calls

**State** : settled · 2026-12-25

**Resolves** : [A plugin learns nothing about Devotion](../../rules/plugins/a-plugin-learns-nothing.md)

**Solution** : The approved manifest is stored and compared, and one reader parses the plugin's state.

**Diagram** :

```text
manifest approved = manifest offered ? open : closed
```

**How** : (plugins/connect-services, `services/plugin_service.rs`, `docs/plugins.md`.) Each rule is silent when broken:

- **A plugin gets nothing of Devotion**: no address, token, user or data. A feature that sends it a block or a name needs its own approval line in the manifest first.
- **Every route goes through `Access::admin_in_person`**, the stream included. A shared dashboard shares the widget's place, not the plugin.
- **What was approved is stored, what is offered is compared** (`Manifest`, known fields only). A new field that widens what a plugin may do must enter that struct, or it changes without anyone asked.
- **`lib/plugins.ts` is the only reader of a plugin's state.** Never render its markup, open its links or load a picture by address: an SVG is safe because it sits in an `<img>` from a `data:` URL.
- The stream ends every 10 minutes on purpose: that is when rights and manifest are checked again.

Reference: [plugins.md](../../plugins.md).

**Tickets** : [`plugins/grant-plugin-rights`](../../tickets/plugins/grant-plugin-rights.md), [`plugins/register-block-types`](../../tickets/plugins/register-block-types.md), [`plugins/sandbox-execution`](../../tickets/plugins/sandbox-execution.md), [`plugins/build-event-bus`](../../tickets/plugins/build-event-bus.md), [`plugins/detect-conflicts`](../../tickets/plugins/detect-conflicts.md), [`trials/try-screens-on-a-computer`](../../tickets/trials/try-screens-on-a-computer.md)
