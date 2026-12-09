/** The settings window's tabs. The popup opens the window on one of them by
 *  name (Rust's `open_settings` passes it on), so the names are both
 *  windows' to know. */
const SETTINGS_TABS = ["ai", "prompts", "general"] as const;
export type SettingsTab = (typeof SETTINGS_TABS)[number];

export function isSettingsTab(value: unknown): value is SettingsTab {
  return (SETTINGS_TABS as readonly unknown[]).includes(value);
}
