# Codex usage

## How to use it

Select **Refresh Usage** on a closed profile card. The card shows the
remaining percentage for the Codex quota windows returned by the service,
the credit balance when available, and the last successful refresh time.
Hover over a quota to see its next reset time when the service reports it.
A reported zero balance is displayed as zero. When the balance is missing,
the card shows its availability without estimating a number.

If the card is running, use **Quit ChatGPT** in its menu before refreshing.
The last reading remains visible while ChatGPT is open and when a refresh
fails. Setup confirmation and reported reauthentication clear a reading so it
is not mistaken for the usage of a newly signed-in account.

Enable automatic refresh in **Settings** by saving an interval in seconds.
The manager checks each closed account in turn, including when the manager
is hidden in the notification area. It checks open accounts in a later round
after they close. A round already in progress finishes before the next
begins. Save zero to turn automatic refresh off.

## Integration boundary

The manager starts Codex App Server from the validated ChatGPT Store
installation with the selected profile's existing Codex directory. It uses
local stdio to read the account type and Codex rate limits. Only one manual
or automatic request runs at a time. The desktop window for the profile
stays closed while the query runs. The manager waits for the helper to exit
before opening the same profile and verifies release before storing the result.

The cache contains only quota percentages, reset times, credit data and
refresh timestamps. It is keyed by the existing profile UUID. Account
responses are not stored. Credentials remain under the official app's
management. A successful query confirms that the profile's Codex session can
read current limits. The result does not cover every Chat or Work quota.
[Codex App Server protocol](https://learn.chatgpt.com/docs/app-server#6-rate-limits-chatgpt)

## Windows acceptance

- Environment was Windows 11 with ChatGPT Desktop 26.1218.6710.0.
- Before reboot the installed manager completed 1 → 2 → 1, closing each
  prior managed process before the next launch. The manager restarted and
  recovered the live profile.
- Windows restarted from the 15:23:09 UTC boot to the 17:36:21 UTC boot.
  With both desktop profiles closed, authenticated Codex requests succeeded
  for two distinct accounts. Both quota windows and a credit balance were
  returned for each. Account identities and private quota readings are
  omitted from this report.
- Installed 1.2.0 over 1.1.0. Clicked Refresh Usage on both real account
  cards while the desktop processes were closed. Both returned separate
  readings, which persisted after restarting the installed manager.
- Reopened both desktop profiles in turn after the Windows restart,
  verified their process-to-profile mapping and closed the second profile
  from the manager. This checks window activation and Codex session
  continuity. It does not directly check Chat or Work authentication.
- 21 Rust tests, 21 Playwright tests and 3 Vitest tests passed. The two
  opt-in Rust integration tests were not rerun for this release. Clippy and
  the NSIS build passed.
