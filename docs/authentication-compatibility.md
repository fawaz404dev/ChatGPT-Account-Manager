# Authentication compatibility

## Observed on Windows

The installed ChatGPT Desktop Store package was OpenAI.Codex 26.1218.6710.0.
The official app initialized its Electron and Codex stores under the requested
paths. The manager showed a sign-in setup state after it verified the new window.
The initial project test observed the official account chooser in an empty
profile. The chooser can offer an existing identity from the operating
environment. No test selected that identity or completed authentication.

The manager relies on the official authentication flow. It passes no account
credentials, intercepts no redirect, reads no authentication files and never
copies authentication material. Browser choice, provider cookies, system
passkeys and protocol routing are controlled by Windows, the browser and ChatGPT.
One managed desktop process at a time reduces the number of possible callback
destinations. An unmanaged default instance can still exist. The manager cannot
guarantee which identity a browser offers or which instance receives a callback.

## Provider checks

| Method | Local test status | Evidence or blocker |
| --- | --- | --- |
| Email and password | BLOCKED | No authorized account and password for this audit |
| Google | BLOCKED | No authorized Google-linked test account |
| Microsoft | BLOCKED | No authorized Microsoft-linked test account |
| Apple | BLOCKED | No authorized Apple-linked test account |
| MFA | BLOCKED | No authorized account configured for a test challenge |
| Passkey | BLOCKED | No authorized test passkey |
| CAPTCHA | NOT TESTED | No challenge was deliberately induced or answered |
| Account selection in official UI | PASS | Official chooser was observed on an empty profile in the baseline test |
| External browser sign-in | BLOCKED | No authorized end-to-end login |
| OAuth redirect to intended profile | BLOCKED | No authorized provider login to complete the callback |
| User confirmation and reported expiration | PASS | Separate persisted metadata exercised with synthetic records |

OpenAI documents the provider account requirements and available authentication
methods. These pages are guidance for signing in. The Windows integration in
this manager has its own compatibility tests. [Login help](https://help.openai.com/en/articles/7426629-why-cant-i-log-in-to-chatgpt) · [MFA](https://help.openai.com/en/articles/7967234-managing-multi-factor-authentication-mfa) · [Passkeys](https://help.openai.com/en/articles/20001039-passkeys-to-secure-your-openai-account)

## Manual acceptance with authorized accounts

Start with two new manager profiles. Use the required sign-in method directly
in ChatGPT or the browser it opens. Verify the identity and workspace in the
intended ChatGPT window before selecting **I signed in** in the manager. If the
browser offers the wrong account, use its account chooser or the intended
browser profile. If the callback reaches a different window, keep the setup
unconfirmed and retry through the intended official window.

Quit and reopen each managed profile. Switch A → B → A and verify which account
and conversation appear each time. Repeat after restarting the manager,
restarting Windows, losing connectivity and installing a requalified Store
update. If ChatGPT requests another login, use **Mark login required** and
complete the official flow again. Do not share test credentials with the manager.
