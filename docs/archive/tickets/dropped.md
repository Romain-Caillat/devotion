# Dropped tickets

Given up by the owner on 26 December 2026. Their text is in [the old backlog](../before-doc-kit/TICKETS.md).

| Ticket | Why |
| --- | --- |
| `plugins/sandbox-execution` | Plugins are separate services since 25 December 2026: nothing of theirs runs inside Devotion |
| `plugins/build-event-bus` | Same reason: plugins never talk to each other through Devotion |
| `plugins/detect-conflicts` | Same reason: two services cannot claim the same thing |
| `plugins/register-block-types` | No plugin needs a block of its own today |
| `alerts/deliver-multi-channel` | One channel done well, the phone, comes first |
| `intelligence/propose-workflows` | Suggesting automations is worth a look once automations exist |
| `platform/integrate-with-os` | Little use next to a browser tab. Direct links already work |
| `platform/ship-native-apps` | The owner builds the apps they need. Shipping them to others can wait |

## Merged into another ticket

| Ticket | Now in |
| --- | --- |
| `intelligence/validate-by-risk` | `intelligence/automate-workflows` |
| `alerts/configure-preferences` | `alerts/send-push-notifications` |
| `platform/settle-known-limits` | `platform/fix-triaged-defects` |
| `capture/import-from-email` | `capture/turn-mail-into-entry` |
