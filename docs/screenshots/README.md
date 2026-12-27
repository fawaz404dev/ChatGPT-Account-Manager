# Interface captures

The captures show the real interface rendered against a synthetic Tauri command and event bridge. Account identities, emails, quota readings and balances are fixtures. TAKWED branding and the public developer contact panel are part of the interface.

| Surface | English light | English dark | Arabic light | Arabic dark |
| --- | --- | --- | --- | --- |
| Dashboard and quota cards | [View](dashboard-en-light.png) | [View](dashboard-en-dark.png) | [View](dashboard-ar-light.png) | [View](dashboard-ar-dark.png) |
| Add account | [View](add-account-en-light.png) | [View](add-account-en-dark.png) | [View](add-account-ar-light.png) | [View](add-account-ar-dark.png) |
| Account options | [View](account-menu-en-light.png) | [View](account-menu-en-dark.png) | [View](account-menu-ar-light.png) | [View](account-menu-ar-dark.png) |
| Settings | [View](settings-en-light.png) | [View](settings-en-dark.png) | [View](settings-ar-light.png) | [View](settings-ar-dark.png) |
| Switch and import progress | [View](switching-en-light.png) | [View](switching-en-dark.png) | [View](switching-ar-light.png) | [View](switching-ar-dark.png) |

| Additional surface | English light | Arabic dark |
| --- | --- | --- |
| Welcome | [View](welcome-en-light.png) | [View](welcome-ar-dark.png) |
| Compatibility state | [View](compatibility-en-light.png) | [View](compatibility-ar-dark.png) |
| Search and filtering | [View](search-en-light.png) | [View](search-ar-dark.png) |
| Edit account | [View](edit-account-en-light.png) | [View](edit-account-ar-dark.png) |
| Sign-in confirmation | [View](confirm-sign-in-en-light.png) | [View](confirm-sign-in-ar-dark.png) |
| Codex history link | [View](link-history-en-light.png) | [View](link-history-ar-dark.png) |
| Remove account | [View](remove-account-en-light.png) | [View](remove-account-ar-dark.png) |
| Restore archived accounts | [View](removed-accounts-en-light.png) | [View](removed-accounts-ar-dark.png) |
| About and shortcuts | [View](about-en-light.png) | [View](about-ar-dark.png) |
| Developer credits | [View](developer-en-light.png) | [View](developer-ar-dark.png) |
| Notification-area menu | [View](tray-en-light.png) | [View](tray-ar-dark.png) |

## Reproduce

From the repository root on a Windows machine with Node.js 24 and Microsoft Edge, run **npm ci** and **npm run screenshots**. Playwright starts Vite, opens each view, waits for fonts, and writes the captures here. It does not read account data or launch ChatGPT.
