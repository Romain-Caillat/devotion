/** The settings' sections anyone has, by their anchor on `/settings`. The
 *  administrators' own are left out: only the server knows who sees them. */
export const SETTINGS_SECTIONS = [
  { id: 'passkeys', title: 'settings:sections.passkeys' },
  { id: 'protection', title: 'settings:sections.protection' },
  { id: 'devices', title: 'settings:sections.devices' },
  { id: 'household', title: 'household:section.title' },
  { id: 'assistant', title: 'settings:sections.assistant' },
  { id: 'agents', title: 'settings:sections.agents' },
  { id: 'language', title: 'settings:sections.language' },
  { id: 'theme', title: 'settings:sections.theme' },
  { id: 'backups', title: 'settings:sections.backups' },
  { id: 'import', title: 'settings:sections.import' },
  { id: 'export', title: 'settings:sections.export' },
  { id: 'search-index', title: 'settings:sections.searchIndex' },
  { id: 'offline', title: 'settings:sections.offline' },
  { id: 'calendar-apps', title: 'settings:sections.calendarApps' },
  { id: 'mails', title: 'settings:sections.mailboxes' },
  { id: 'debug-mode', title: 'settings:sections.debugMode' },
] as const
